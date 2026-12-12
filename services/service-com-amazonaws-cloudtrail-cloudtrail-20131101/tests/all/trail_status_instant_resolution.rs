// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION a trail's status report renders its instants at, driven end to end
//! over the wire through the shared harness (`tests/all/emulator.rs`).
//!
//! THE RULE UNDER TEST: CloudTrail reports a trail's logging and delivery instants as
//! WHOLE seconds since the epoch, so every `Date` member of `GetTrailStatus`
//! (`LatestDeliveryTime`, `StartLoggingTime`, `StopLoggingTime`, … —
//! `smithy_query(query="operation",operation="GetTrailStatus")` lists them) carries
//! the stored instant TRUNCATED to the second it falls in, never a sub-second
//! fraction, and never an instant later than the one it reports. That is the same
//! resolution the deprecated String half of the report already renders
//! (`2026-10-21T21:38:12Z`), so the two halves of the report state one instant.
//!
//! The rows span the states a trail reaches through this API — logging, logged and
//! stopped, stopped and started again — and both forms `Name` takes, which is what
//! the rule generalises over: the resolution is a property of the report, not of one
//! member or one trail state. The stored instant each member is rendered from is read
//! out of the service's own registry, so what is asserted is the CONVERSION rather
//! than one run's clock value.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use super::emulator::{Emulator, HOME_REGION};

/// The bucket every trail in this suite delivers to; the harness records it for the
/// call, so the trails these rows create are accepted.
const BUCKET: &str = "trail-status-resolution-logs";

/// Every `Date` member `GetTrailStatusResponse` carries, from
/// `smithy_query(query="operation",operation="GetTrailStatus")`: the members whose
/// target is `Date` (timestamp). A member the trail has no instant for is omitted, so
/// each row asserts the rule on the ones that ARE reported.
const DATE_MEMBERS: [&str; 6] = [
    "LatestDeliveryTime",
    "LatestNotificationTime",
    "StartLoggingTime",
    "StopLoggingTime",
    "LatestCloudWatchLogsDeliveryTime",
    "LatestDigestDeliveryTime",
];

/// The deprecated String member that states the same instant as each `Date` member,
/// for the members whose twin the report carries — the other half of the pair this
/// resolution keeps in step.
const STRING_TWIN: [(&str, &str); 4] = [
    ("StartLoggingTime", "TimeLoggingStarted"),
    ("StopLoggingTime", "TimeLoggingStopped"),
    ("LatestDeliveryTime", "LatestDeliveryAttemptTime"),
    ("LatestDeliveryTime", "LatestDeliveryAttemptSucceeded"),
];

/// The ARN a trail called `name` carries in [`HOME_REGION`] — the second form `Name`
/// takes ("the name or the CloudTrail ARN of the trail").
fn trail_arn(name: &str) -> String {
    format!(
        "arn:aws:cloudtrail:{HOME_REGION}:{}:trail/{name}",
        engine::emulator_account_id()
    )
}

/// The whole second `at` falls in, as the epoch second a reported `Date` must carry.
fn whole_second(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(UNIX_EPOCH)
            .expect("an instant at or after the epoch")
            .as_secs(),
    )
    .expect("an epoch second inside i64")
}

/// Assert every `Date` member `status` reports carries a whole-second epoch number,
/// and that each one whose deprecated String twin the report carries states the same
/// instant.
fn assert_whole_second_members(case: &str, status: &Value) {
    let mut reported = 0;
    for member in DATE_MEMBERS {
        let Some(value) = status.get(member).filter(|value| !value.is_null()) else {
            continue;
        };
        reported += 1;
        let seconds = value.as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: {member} must be reported as a timestamp, got {value:?}")
        });
        assert_eq!(
            seconds.fract(),
            0.0,
            "case {case:?}: {member} must be a whole-second epoch number, got {value:?}"
        );
        assert!(
            seconds > 0.0,
            "case {case:?}: {member} must report an instant after the epoch, got {value:?}"
        );
    }
    assert!(
        reported > 0,
        "case {case:?}: expected the report to carry at least one instant, got {status:?}"
    );

    for (date_member, string_member) in STRING_TWIN {
        let Some(stated) = status.get(date_member).filter(|value| !value.is_null()) else {
            continue;
        };
        let seconds = stated.as_f64().unwrap_or_default() as i64;
        let expected = aws_smithy_types::DateTime::from_secs(seconds)
            .fmt(aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default();
        assert_eq!(
            status.get(string_member).and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: {string_member} must state {date_member}'s instant {expected:?}, \
             got {status:?}"
        );
    }
}

/// RULE: every `Date` member of a trail's status is the stored instant truncated to
/// the second, in every state the trail reaches and under either form of `Name`.
#[tokio::test]
async fn every_reported_instant_is_a_whole_second() {
    let emulator = Emulator::new();

    // Rows: the logging calls made on the trail, in order, whether the stop leg has
    // been reached, and the form `Name` takes when the status is read.
    let rows: [(&str, &str, &[&str], bool, bool); 4] = [
        (
            "a trail that is logging",
            "resolution-logging",
            &["StartLogging"],
            false,
            false,
        ),
        (
            "a trail that logged and stopped",
            "resolution-stopped",
            &["StartLogging", "StopLogging"],
            true,
            false,
        ),
        (
            "a trail that stopped and started again",
            "resolution-restarted",
            &["StartLogging", "StopLogging", "StartLogging"],
            true,
            false,
        ),
        (
            "a trail that logged and stopped, read by its ARN",
            "resolution-stopped-by-arn",
            &["StartLogging", "StopLogging"],
            true,
            true,
        ),
    ];

    for (case, name, logging_calls, expect_stop, by_arn) in rows {
        emulator
            .call(
                "CreateTrail",
                &json!({ "Name": name, "S3BucketName": BUCKET }),
            )
            .await
            .expect_ok(case);
        for operation in logging_calls {
            emulator
                .call(operation, &json!({ "Name": name }))
                .await
                .expect_ok(&format!("{case}: {operation}"));
        }

        let identifier = if by_arn {
            trail_arn(name)
        } else {
            name.to_string()
        };
        let reply = emulator
            .call("GetTrailStatus", &json!({ "Name": identifier }))
            .await;
        let status = reply.expect_ok(case).clone();
        assert_whole_second_members(case, &status);

        // Both logging instants are reported once the trail has reached them, so the
        // rule is asserted on the stop leg too and not only on the start leg.
        assert!(
            status.get("StartLoggingTime").is_some(),
            "case {case:?}: a trail that started logging reports StartLoggingTime, got {status:?}"
        );
        assert_eq!(
            status.get("StopLoggingTime").is_some(),
            expect_stop,
            "case {case:?}: StopLoggingTime is reported exactly once logging has been \
             stopped, got {status:?}"
        );

        // The reported instants come from the registry the handler read, truncated —
        // never rounded up — to the second they fall in.
        let stored = {
            let state = emulator.state();
            let store = state.lock();
            store
                .trails
                .get(&(name.to_string(), HOME_REGION.to_string()))
                .expect("the trail the row created")
                .status
                .clone()
        };
        for (member, instant) in [
            ("StartLoggingTime", stored.start_logging_time),
            ("StopLoggingTime", stored.stop_logging_time),
        ] {
            let Some(instant) = instant else {
                continue;
            };
            let expected = whole_second(instant);
            assert_eq!(
                status.get(member).and_then(Value::as_f64),
                Some(expected as f64),
                "case {case:?}: {member} must report the stored instant truncated to \
                 {expected}, got {status:?}"
            );
        }
    }
}
