// SPDX-License-Identifier: CC0-1.0

//! WHICH CALL a client makes next cannot decide whether a delivery happens, driven over the
//! awsJson1_1 wire with Amazon S3 beside this service on ONE engine.
//!
//! The rule under test: a delivery the stored schedule has ALREADY made due is performed
//! before any call that replaces or drops the instant that owes it, so the delivery happens
//! for the definition it was owed for whether the client's next call reads the definition
//! (`DescribeReportDefinitions`), replaces it (`ModifyReportDefinition`) or deletes it
//! (`DeleteReportDefinition`). The outcome is therefore the CLOCK's: a client that updates a
//! report, or deletes it, instead of reading it does not call the owed delivery off.
//!
//! The rows differ along what the rule generalises over: the destination the definition names,
//! the prefix the report is delivered under, the format, compression and time unit it carries
//! (the table `recorded_report_delivery` spans), how far PAST the due instant the clock stands
//! when the next call arrives (exactly at it, a millisecond past it, a whole further span past
//! it), and which call that next one is. Every span is crossed by advancing the emulator's own
//! clock, so nothing here waits for time to pass.
//!
//! WHAT a delivery writes and the outcomes a destination can give one are
//! `recorded_report_delivery`'s subject and are not restated here: every row of this suite
//! uses a destination that grants the delivery, so the delivery that was owed is observable
//! both in the report's `ReportStatus` and as the manifest object in the bucket.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_costandusagereportservice_awsorigamiservicegatewayservice as cur;

use super::recorded_report_delivery::{assert_delivered, delivery_grant, Emulator, Row, ROWS};

/// The modelled `LastStatus` of a delivery whose manifest IS in the destination bucket, read
/// off the service's own constant.
const DELIVERED: &str = cur::state::LAST_STATUS_SUCCESS;

/// The prefix the replacement definition delivers under: a prefix that is NOT the one the
/// owed delivery was earned under, so the two deliveries land at different keys and the one
/// the clock owed is visibly the previous definition's.
const REPLACEMENT_PREFIX: &str = "replaced-cur";

/// How far past the instant the first delivery falls due the clock stands when the next call
/// arrives. Every row is at or past that instant — which is what makes the delivery OWED —
/// and they differ in by how much: exactly at it, a millisecond past it, and a whole further
/// span past it.
fn overshoots() -> Vec<(&'static str, Duration)> {
    vec![
        ("exactly at the due instant", cur::state::DELIVERY_INTERVAL),
        (
            "a millisecond past the due instant",
            cur::state::DELIVERY_INTERVAL + Duration::from_millis(1),
        ),
        (
            "a whole further span past the due instant",
            cur::state::DELIVERY_INTERVAL * 2,
        ),
    ]
}

/// The key a delivery of `report_name` under [`REPLACEMENT_PREFIX`] writes its manifest at.
fn replacement_manifest_key(report_name: &str) -> String {
    format!("{REPLACEMENT_PREFIX}/{report_name}/{report_name}-Manifest.json")
}

/// The report definition of `row` delivering under [`REPLACEMENT_PREFIX`] instead: the
/// replacement an update submits.
fn replacement_definition(row: &Row) -> Value {
    let mut definition = row.definition();
    definition["S3Prefix"] = json!(REPLACEMENT_PREFIX);
    definition
}

/// Create `row`'s report against a destination that grants the delivery, and stand the
/// emulator's clock `overshoot` past the call — so the first delivery is owed and nothing has
/// read the definition since.
async fn with_an_owed_delivery(case: &str, row: &Row, overshoot: Duration) -> Emulator {
    let emulator = Emulator::new();
    emulator
        .bucket_with(case, row.bucket, Some(&delivery_grant(row.bucket)))
        .await;
    let (status, body) = emulator
        .call(
            "PutReportDefinition",
            &json!({ "ReportDefinition": row.definition() }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the definition must be accepted, got {status} with {body:?}"
    );
    emulator.advance(overshoot);
    emulator
}

/// Assert that Amazon S3 holds no object at `key` of `bucket`: the delivery that would write
/// it is not due yet, so nothing may have written it.
async fn assert_no_object(case: &str, emulator: &Emulator, bucket: &str, key: &str) {
    let (status, body) = emulator.object(bucket, key).await;
    assert!(
        (400..500).contains(&status),
        "case {case:?}: expected no object at {key:?} of {bucket:?}, got {status} with {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// Assert that Amazon S3 serves the manifest of `report_name` at `key` of `bucket`: the
/// delivery that was owed really wrote its artifact there.
async fn assert_manifest(
    case: &str,
    emulator: &Emulator,
    bucket: &str,
    key: &str,
    report_name: &str,
) {
    let (status, body) = emulator.object(bucket, key).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: expected the manifest at {key:?} of {bucket:?}, got {status} with {:?}",
        String::from_utf8_lossy(&body)
    );
    let manifest: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    assert_eq!(
        (manifest["reportName"].clone(), manifest["bucket"].clone()),
        (json!(report_name), json!(bucket)),
        "case {case:?}: expected the manifest of {report_name:?} in {bucket:?}, got {manifest:?}"
    );
}

#[tokio::test]
async fn an_update_performs_the_delivery_the_clock_had_already_made_due() {
    // The update REPLACES the stored due instant, so what that instant already owed is
    // performed first: the report's status states the delivery and the destination holds its
    // manifest at the key the PREVIOUS definition's prefix put it at, with nothing yet at the
    // replacement's own key — the update's own delivery is not due until a span after it.
    for row in ROWS {
        for (overshoot_case, overshoot) in overshoots() {
            let case = format!("{} / {overshoot_case} / an update follows", row.case);
            let emulator = with_an_owed_delivery(&case, row, overshoot).await;

            let (status, body) = emulator
                .call(
                    "ModifyReportDefinition",
                    &json!({
                        "ReportName": row.report_name(),
                        "ReportDefinition": replacement_definition(row),
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the update must be served, got {status} with {body:?}"
            );

            // The delivery the clock owed happened, and the read that observes it crosses no
            // span of its own.
            let reported = emulator.described_as(&case, &row.report_name()).await;
            assert_delivered(&case, &reported["ReportStatus"], DELIVERED);
            assert_manifest(
                &case,
                &emulator,
                row.bucket,
                &row.manifest_key(),
                &row.report_name(),
            )
            .await;
            // The update was applied all the same, and the delivery it owes is not due yet.
            assert_eq!(
                reported["S3Prefix"],
                json!(REPLACEMENT_PREFIX),
                "case {case:?}: expected the replacement definition to be stored, got \
                 {reported:?}"
            );
            assert_no_object(
                &case,
                &emulator,
                row.bucket,
                &replacement_manifest_key(&row.report_name()),
            )
            .await;

            // And the delivery the update owes is performed a span after the update, under the
            // prefix the replacement names.
            emulator.cross_the_delivery_span();
            assert_delivered(
                &case,
                &emulator.report_status(&case, &row.report_name()).await,
                DELIVERED,
            );
            assert_manifest(
                &case,
                &emulator,
                row.bucket,
                &replacement_manifest_key(&row.report_name()),
                &row.report_name(),
            )
            .await;
        }
    }
}

#[tokio::test]
async fn the_owed_delivery_goes_to_the_destination_the_definition_that_earned_it_named() {
    // The delivery the clock owed is a delivery OF THE STORED DEFINITION, so an update that
    // moves the report onto another bucket does not move it: it lands in the destination the
    // previous definition named, and the destination the update names holds nothing until the
    // delivery that update owes falls due.
    for row in ROWS {
        for (overshoot_case, overshoot) in overshoots() {
            let case = format!("{} / {overshoot_case} / the update moves it", row.case);
            let emulator = with_an_owed_delivery(&case, row, overshoot).await;

            // A bucket this emulator's object store does not hold: there is no policy to
            // refuse the update with, so it is served.
            let moved_to = format!("{}-moved", row.bucket);
            let mut moved = row.definition();
            moved["S3Bucket"] = json!(moved_to);
            let (status, body) = emulator
                .call(
                    "ModifyReportDefinition",
                    &json!({ "ReportName": row.report_name(), "ReportDefinition": moved }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the update must be served, got {status} with {body:?}"
            );

            assert_delivered(
                &case,
                &emulator.report_status(&case, &row.report_name()).await,
                DELIVERED,
            );
            assert_manifest(
                &case,
                &emulator,
                row.bucket,
                &row.manifest_key(),
                &row.report_name(),
            )
            .await;
            assert_no_object(&case, &emulator, &moved_to, &row.manifest_key()).await;
        }
    }
}

#[tokio::test]
async fn a_delete_performs_the_delivery_the_clock_had_already_made_due() {
    // The delete DROPS the stored due instant with the report, so what that instant already
    // owed is performed first: the destination holds the delivery's manifest even though the
    // report itself is gone, and the account no longer holds the definition.
    for row in ROWS {
        for (overshoot_case, overshoot) in overshoots() {
            let case = format!("{} / {overshoot_case} / a delete follows", row.case);
            let emulator = with_an_owed_delivery(&case, row, overshoot).await;

            let (status, body) = emulator
                .call(
                    "DeleteReportDefinition",
                    &json!({ "ReportName": row.report_name() }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the delete must be served, got {status} with {body:?}"
            );

            assert_manifest(
                &case,
                &emulator,
                row.bucket,
                &row.manifest_key(),
                &row.report_name(),
            )
            .await;

            let (status, body) = emulator.call("DescribeReportDefinitions", &json!({})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: DescribeReportDefinitions must answer 200, got {status} with \
                 {body:?}"
            );
            let held: Vec<&str> = body["ReportDefinitions"]
                .as_array()
                .map(|listed| {
                    listed
                        .iter()
                        .filter_map(|definition| definition["ReportName"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            assert!(
                held.is_empty(),
                "case {case:?}: expected the account to hold no report after the delete, got \
                 {held:?}"
            );
        }
    }
}
