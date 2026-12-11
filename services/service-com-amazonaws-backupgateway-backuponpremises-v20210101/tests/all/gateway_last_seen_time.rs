// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `LastSeenTime` a gateway reports: WHEN its appliance last
//! communicated with the cloud.
//!
//! Every case drives real `POST /` awsJson1_0 requests through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour
//! and the only way a later request can see what an earlier one wrote is the shared store.
//!
//! The rule under test: a gateway's `LastSeenTime` is when its appliance was last heard
//! from, so every call this service carries out ON that appliance — one whose write the
//! appliance itself applies: the software update it installs, the maintenance window it
//! applies updates in, the bandwidth schedule it throttles its transfers by — moves the
//! record's `LastSeenTime` to the instant of the call, and never backwards. A call that
//! writes the CLOUD-side record alone (its display name, the server it is linked to, its
//! tags) reaches no appliance, and a read reports; so neither moves it, and neither does
//! any call move the record's created time.
//!
//! The table below spans that class rather than one operation: every operation of this
//! service that names a gateway, on both sides of the rule, with the two forms of a
//! maintenance window and both a set and a cleared bandwidth schedule — and the movement is
//! asserted against the window of the call, never against a wall-clock wait.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::service_state;

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, epoch_secs, split_last_seen, INSTANT_TOLERANCE_SECS,
};
use crate::gateway_server_association::{associate, import};

/// How far back a case moves the stored instant before the call under test, so "the field
/// moved" and "the field stands where it stood" are both unambiguous without waiting for
/// any span to pass.
const WELL_BEFORE: Duration = Duration::from_secs(3_600);

/// What the stored record carries: the instant the appliance was last heard from, and the
/// instant the record was created.
fn stored_times(engine: &Arc<engine::InMemoryEngine>, arn: &str) -> (SystemTime, SystemTime) {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let store = state.lock();
    let record = store
        .gateway(arn)
        .unwrap_or_else(|| panic!("no gateway stored under {arn}"));
    (record.last_seen_time, record.created_time)
}

/// Move the stored `LastSeenTime` of `arn` to `at`, and hand back the instant now on the
/// record.
///
/// A case sets the field where it wants it rather than waiting: the rule is about which
/// CALL moves it, so a stored instant well away from the call's own is what makes the
/// answer visible.
fn set_last_seen(engine: &Arc<engine::InMemoryEngine>, arn: &str, at: SystemTime) -> SystemTime {
    let state = service_state(&**engine).expect("the in-memory engine must expose this state");
    let mut store = state.lock();
    let record = store
        .gateway_mut(arn)
        .unwrap_or_else(|| panic!("no gateway stored under {arn}"));
    record.last_seen_time = at;
    record.last_seen_time
}

/// The `LastSeenTime` `GetGateway` reports for `arn`, in epoch seconds.
async fn reported_last_seen(router: &MultiServiceRouter, arn: &str) -> f64 {
    let reply = call(router, "GetGateway", &json!({ "GatewayArn": arn })).await;
    assert_eq!(
        reply.status, 200,
        "reading {arn}: GetGateway must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let gateway = reply
        .body
        .get("Gateway")
        .cloned()
        .unwrap_or_else(|| panic!("no Gateway in {:?}", reply.body));
    split_last_seen(&gateway).1
}

/// The `LastSeenTime` `ListGateways` reports for `arn`, in epoch seconds: the summary shape
/// and the details shape report one field of one record, so both are read in every case.
async fn listed_last_seen(router: &MultiServiceRouter, arn: &str) -> f64 {
    let reply = call(router, "ListGateways", &json!({})).await;
    assert_eq!(
        reply.status, 200,
        "ListGateways must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let listed = reply
        .body
        .get("Gateways")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("no Gateways in {:?}", reply.body))
        .iter()
        .find(|gateway| gateway.get("GatewayArn").and_then(Value::as_str) == Some(arn))
        .unwrap_or_else(|| panic!("{arn} is not in the listing {:?}", reply.body))
        .clone();
    split_last_seen(&listed).1
}

/// One row of the table: an operation that names a gateway, and whether the appliance
/// carries that call out.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The request body, built from the gateway's ARN and the imported server's ARN.
    body: fn(&str, &str) -> Value,
    /// Whether the gateway must be associated with that server before the call.
    associated: bool,
    /// Whether the call reaches the APPLIANCE, so `LastSeenTime` must move to the instant
    /// of the call. `false` is a call that writes the cloud-side record alone, or a read.
    reaches_the_appliance: bool,
}

/// Every operation of this service that names a gateway, on both sides of the rule.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the appliance software update",
            operation: "UpdateGatewaySoftwareNow",
            body: |gateway, _| json!({ "GatewayArn": gateway }),
            associated: false,
            reaches_the_appliance: true,
        },
        Row {
            case: "a weekly maintenance window",
            operation: "PutMaintenanceStartTime",
            body: |gateway, _| {
                json!({
                    "GatewayArn": gateway,
                    "HourOfDay": 3,
                    "MinuteOfHour": 30,
                    "DayOfWeek": 2,
                })
            },
            associated: false,
            reaches_the_appliance: true,
        },
        Row {
            case: "a monthly maintenance window",
            operation: "PutMaintenanceStartTime",
            body: |gateway, _| {
                json!({
                    "GatewayArn": gateway,
                    "HourOfDay": 23,
                    "MinuteOfHour": 59,
                    "DayOfMonth": 28,
                })
            },
            associated: false,
            reaches_the_appliance: true,
        },
        Row {
            case: "a bandwidth rate-limit schedule",
            operation: "PutBandwidthRateLimitSchedule",
            body: |gateway, _| {
                // Every member of an interval is modelled required and the rate is bounded
                // at `AverageUploadRateLimitInBitsPerSec` range 51200..8000000000000
                // (`smithy_query(query="shape",shape="BandwidthRateLimitInterval")`).
                json!({
                    "GatewayArn": gateway,
                    "BandwidthRateLimitIntervals": [{
                        "AverageUploadRateLimitInBitsPerSec": 51_200,
                        "StartHourOfDay": 1,
                        "StartMinuteOfHour": 0,
                        "EndHourOfDay": 5,
                        "EndMinuteOfHour": 59,
                        "DaysOfWeek": [1, 3, 5],
                    }],
                })
            },
            associated: false,
            reaches_the_appliance: true,
        },
        Row {
            case: "a bandwidth rate-limit schedule cleared to no intervals",
            operation: "PutBandwidthRateLimitSchedule",
            body: |gateway, _| {
                json!({ "GatewayArn": gateway, "BandwidthRateLimitIntervals": [] })
            },
            associated: false,
            reaches_the_appliance: true,
        },
        Row {
            case: "the gateway's display name",
            operation: "UpdateGatewayInformation",
            body: |gateway, _| {
                json!({ "GatewayArn": gateway, "GatewayDisplayName": "gw-renamed" })
            },
            associated: false,
            reaches_the_appliance: false,
        },
        Row {
            case: "a tag written on the record",
            operation: "TagResource",
            body: |gateway, _| {
                json!({
                    "ResourceARN": gateway,
                    "Tags": [{ "Key": "env", "Value": "test" }],
                })
            },
            associated: false,
            reaches_the_appliance: false,
        },
        Row {
            case: "a tag removed from the record",
            operation: "UntagResource",
            body: |gateway, _| {
                json!({ "ResourceARN": gateway, "TagKeys": ["env"] })
            },
            associated: false,
            reaches_the_appliance: false,
        },
        Row {
            case: "the server the gateway is linked to",
            operation: "AssociateGatewayToServer",
            body: |gateway, server| {
                json!({ "GatewayArn": gateway, "ServerArn": server })
            },
            associated: false,
            reaches_the_appliance: false,
        },
        Row {
            case: "the server link cleared",
            operation: "DisassociateGatewayFromServer",
            body: |gateway, _| json!({ "GatewayArn": gateway }),
            associated: true,
            reaches_the_appliance: false,
        },
        Row {
            case: "a read of the one record",
            operation: "GetGateway",
            body: |gateway, _| json!({ "GatewayArn": gateway }),
            associated: false,
            reaches_the_appliance: false,
        },
        Row {
            case: "a read of the listing",
            operation: "ListGateways",
            body: |_, _| json!({}),
            associated: false,
            reaches_the_appliance: false,
        },
    ]
}

/// A call the APPLIANCE carries out moves `LastSeenTime` to the instant of that call; a call
/// that writes the cloud-side record alone, and every read, leave it where it stands. The
/// created time of the record moves for neither.
#[tokio::test]
async fn only_a_call_the_appliance_carries_out_moves_last_seen_time() {
    for (index, row) in rows().into_iter().enumerate() {
        // One engine per row, so the listing below reports exactly the gateway under test
        // and no row can see what another wrote.
        let engine = build_engine();
        let router = build_router(&engine);
        let gateway_arn = create(&router, &format!("gw-seen-{index}")).await;
        let server_arn = import(&router, &format!("hv-seen-{index}"), "198.51.100.90").await;
        if row.associated {
            let linked = associate(&router, &gateway_arn, &server_arn).await;
            assert_eq!(
                linked.status, 200,
                "case {:?}: the association must answer 200, got {} {:?}",
                row.case, linked.status, linked.body
            );
        }
        // The untag row removes a key the record really carries.
        let tagged = call(
            &router,
            "TagResource",
            &json!({
                "ResourceARN": gateway_arn,
                "Tags": [{ "Key": "env", "Value": "test" }],
            }),
        )
        .await;
        assert_eq!(
            tagged.status, 200,
            "case {:?}: TagResource must answer 200, got {} {:?}",
            row.case, tagged.status, tagged.body
        );

        let (_, created_time) = stored_times(&engine, &gateway_arn);
        let stood_at = set_last_seen(&engine, &gateway_arn, created_time - WELL_BEFORE);

        let requested_at = SystemTime::now();
        let reply = call(
            &router,
            row.operation,
            &(row.body)(&gateway_arn, &server_arn),
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: {} must answer 200, got {} {:?}",
            row.case,
            row.operation,
            reply.status,
            reply.body
        );
        let answered_at = SystemTime::now();

        let (seen, created_after) = stored_times(&engine, &gateway_arn);
        if row.reaches_the_appliance {
            assert!(
                seen >= requested_at && seen <= answered_at,
                "case {:?}: {} is carried out by the appliance, so LastSeenTime must move \
                 into the window of the call, got {seen:?} for a record last seen at \
                 {stood_at:?} and a call between {requested_at:?} and {answered_at:?}",
                row.case,
                row.operation
            );
        } else {
            assert_eq!(
                seen, stood_at,
                "case {:?}: {} reaches no appliance, so LastSeenTime must stand where it \
                 stood, got {seen:?} against {stood_at:?}",
                row.case, row.operation
            );
        }
        assert_eq!(
            created_after, created_time,
            "case {:?}: {} must not move the record's created time, got {created_after:?} \
             against {created_time:?}",
            row.case, row.operation
        );

        // Both readers of the field report the instant the record really holds.
        let expected = epoch_secs(seen);
        for (reader, reported) in [
            ("GetGateway", reported_last_seen(&router, &gateway_arn).await),
            ("ListGateways", listed_last_seen(&router, &gateway_arn).await),
        ] {
            assert!(
                (reported - expected).abs() <= INSTANT_TOLERANCE_SECS,
                "case {:?}: {reader} must report the LastSeenTime the record holds, got \
                 {reported} against {expected}",
                row.case
            );
        }
    }
}

/// `LastSeenTime` is the LATEST instant the appliance was heard from, so a call made with a
/// clock reading behind what the record already carries leaves it alone: a contact that
/// really happened is never rewound. Every appliance call is driven, so the rule holds
/// wherever the field is written.
#[tokio::test]
async fn an_appliance_call_never_moves_last_seen_time_backwards() {
    let engine = build_engine();
    let router = build_router(&engine);

    for (index, row) in rows()
        .into_iter()
        .filter(|row| row.reaches_the_appliance)
        .enumerate()
    {
        let gateway_arn = create(&router, &format!("gw-ahead-{index}")).await;
        // A record whose last contact is dated AHEAD of the call below — the state a clock
        // that has gone back leaves behind.
        let ahead = set_last_seen(&engine, &gateway_arn, SystemTime::now() + WELL_BEFORE);

        let reply = call(&router, row.operation, &(row.body)(&gateway_arn, "")).await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}: {} must answer 200, got {} {:?}",
            row.case,
            row.operation,
            reply.status,
            reply.body
        );

        let (seen, _) = stored_times(&engine, &gateway_arn);
        assert_eq!(
            seen, ahead,
            "case {:?}: {} must not move LastSeenTime backwards, got {seen:?} against the \
             later {ahead:?} the record carried",
            row.case, row.operation
        );
    }
}

/// The instant the record is minted with is the appliance's first contact: a gateway reports
/// its creation instant as `LastSeenTime` until a call reaches its appliance, and the
/// movement is visible to a client that has only this API — no store access needed.
#[tokio::test]
async fn a_minted_record_reports_its_creation_instant_until_a_call_reaches_the_appliance() {
    let engine = build_engine();
    let router = build_router(&engine);

    let created_at = SystemTime::now();
    let gateway_arn = create(&router, "gw-first-contact").await;
    let answered_at = SystemTime::now();

    let minted = reported_last_seen(&router, &gateway_arn).await;
    assert!(
        minted >= epoch_secs(created_at) - INSTANT_TOLERANCE_SECS
            && minted <= epoch_secs(answered_at) + INSTANT_TOLERANCE_SECS,
        "a minted record must report the instant it was created as LastSeenTime, got \
         {minted} for a create between {} and {}",
        epoch_secs(created_at),
        epoch_secs(answered_at)
    );

    // A read reports; the reported instant does not move because it was read.
    assert_eq!(
        reported_last_seen(&router, &gateway_arn).await,
        minted,
        "reading the gateway again must report the same LastSeenTime"
    );

    let triggered_at = SystemTime::now();
    let triggered = call(
        &router,
        "UpdateGatewaySoftwareNow",
        &json!({ "GatewayArn": gateway_arn }),
    )
    .await;
    assert_eq!(
        triggered.status, 200,
        "UpdateGatewaySoftwareNow must answer 200, got {} {:?}",
        triggered.status, triggered.body
    );
    let moved = reported_last_seen(&router, &gateway_arn).await;
    assert!(
        moved > minted && moved >= epoch_secs(triggered_at) - INSTANT_TOLERANCE_SECS,
        "a call the appliance carried out must move the reported LastSeenTime past the \
         creation instant, got {moved} against {minted} for a trigger at {}",
        epoch_secs(triggered_at)
    );
}
