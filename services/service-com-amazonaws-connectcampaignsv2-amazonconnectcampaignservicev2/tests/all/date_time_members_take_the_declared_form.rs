// SPDX-License-Identifier: CC0-1.0

//! The FORM a timestamp member of this model travels in on the JSON wire, driven end to
//! end through one operation of each shape that carries one.
//!
//! Every case drives real HTTP through the router the production entrypoint serves, so
//! each assertion exercises the restJson1 wire protocol, the modelled constraints and
//! the handlers together.
//!
//! The rule under test: a timestamp member whose model declares
//! `@timestampFormat("date-time")` — every timestamp member of this model, since they
//! all target `TimeStamp` (`smithy_query(query="shape", shape="TimeStamp")`) — is READ
//! from and WRITTEN to the wire as an RFC 3339 date-time string, never as the
//! epoch-seconds number the restJson1 protocol defaults to for a member whose schema
//! reports no format. That form is supplied once, for every such member of this service,
//! at the protocol seam `crate::service` installs; this suite drives it through the three
//! shapes that hold a timestamp:
//!
//! * `Schedule$startTime` / `$endTime`, in both directions — `UpdateCampaignSchedule`
//!   reads the window and `DescribeCampaign` reports it back;
//! * `OutboundRequest$expirationTime`, read by `PutOutboundRequestBatch`;
//! * `ProfileOutboundRequest$expirationTime`, read by `PutProfileOutboundRequestBatch`.
//!
//! The rows span what the rule generalises over: the rendering a client sends (an
//! instant on the second and instants carrying a fractional group), which member of the
//! shape carries it, which operation reads it, and which projection reports it back —
//! including `lastModifiedTime`, a timestamp member of the same model that no request
//! carries and that no hand-written schema ever covered, so the form is shown to come
//! from the one seam and not from the shapes that once declared it themselves.
//!
//! A date-time STRING is what tells the declared form apart from the protocol default:
//! the JSON codec reads a bare number as epoch seconds whatever the member's format, but
//! it parses a STRING with the member's format, so an RFC 3339 string reaches a handler
//! only where the `date-time` form is in force — and a response renders one only there
//! too.

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State;
use service_common::date_time_json::{date_time_of, date_time_text};

use super::buffered_requests_keep_what_was_submitted::{running_campaign, take_all};
use super::common::{
    call, create_campaign, describe_campaign, router, router_with_engine, Harness,
};

/// The region every case here signs for.
const REGION: &str = "ap-southeast-2";

/// The instants a row sends, as `(case, seconds since the epoch, nanoseconds)`.
///
/// Each one is well in the future, so no row is about a campaign the clock has completed
/// or a request the buffer has expired; the fractional parts are whole milliseconds,
/// which is the precision this service keeps (`schedule_timestamp_precision.rs` is the
/// rule about the remainder).
fn instants() -> Vec<(&'static str, i64, u32)> {
    vec![
        ("an instant on the second", 4_070_908_800, 0),
        ("an instant carrying milliseconds", 4_070_908_801, 123_000_000),
        ("an instant one millisecond past the second", 4_070_908_802, 1_000_000),
        ("an instant 900 milliseconds past the second", 4_070_995_200, 900_000_000),
    ]
}

/// `secs`.`nanos` as the RFC 3339 text a `date-time` member carries on the wire, through
/// the shared renderer every service of this wire family writes such a member with
/// ([`service_common::date_time_json::date_time_text`]).
fn wire_text(secs: i64, nanos: u32) -> String {
    date_time_text(&DateTime::from_secs_and_nanos(secs, nanos)).expect("a formattable instant")
}

/// The instant `member` of `object` carries, asserting it is on the wire as a date-time
/// STRING — the whole point of the rule — and that the string is one the shared RFC 3339
/// reader accepts ([`service_common::date_time_json::date_time_of`]).
fn date_time_member(object: &Value, member: &str, case: &str) -> DateTime {
    let value = &object[member];
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {member} to be reported as a date-time string, got {value}"
        )
    });
    date_time_of(text).unwrap_or_else(|| {
        panic!("case {case:?}: {member} {text:?} is not an RFC 3339 date-time")
    })
}

/// The `expires_at` the dial buffer of `campaign` holds for the request taken under
/// `client_token`.
fn stored_dial_expiration(
    engine: &engine::InMemoryEngine,
    campaign: &str,
    client_token: &str,
) -> Option<DateTime> {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(REGION, campaign)
        .expect("the campaign under test")
        .outbound_requests
        .get(client_token)
        .map(|stored| stored.expires_at)
}

/// The `expires_at` the profile buffer of `campaign` holds for the request taken under
/// `client_token` — the outer `None` for a token the buffer does not hold, the inner one
/// for a request that carried no expiration.
fn stored_profile_expiration(
    engine: &engine::InMemoryEngine,
    campaign: &str,
    client_token: &str,
) -> Option<Option<DateTime>> {
    engine
        .state::<ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State>()
        .lock()
        .campaign(REGION, campaign)
        .expect("the campaign under test")
        .profile_outbound_requests
        .get(client_token)
        .map(|stored| stored.expires_at)
}

/// A campaign's window is read from the wire as a date-time string and reported back as
/// one: `UpdateCampaignSchedule` takes the text and `DescribeCampaign` answers the same
/// instant, in the same form, for every rendering in the table.
#[tokio::test]
async fn a_schedule_window_travels_as_date_time_strings_in_both_directions() {
    let router = router();
    let id = create_campaign(&router, REGION, "date-time-form-instance", "windowed", None).await;

    for (case, secs, nanos) in instants() {
        // The two members carry DIFFERENT instants, so neither assertion can pass on
        // the other's value: the window opens at the row's instant and closes an hour
        // later.
        let start = wire_text(secs, nanos);
        let end = wire_text(secs + 3_600, nanos);
        let (status, body) = call(
            &router,
            REGION,
            "POST",
            &format!("/v2/campaigns/{id}/schedule"),
            &json!({"schedule": {"startTime": start, "endTime": end}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateCampaignSchedule expected 200 for the date-time strings \
             {start:?}/{end:?}, got {status} {body}"
        );

        let campaign = describe_campaign(&router, REGION, &id, case).await;
        let schedule = &campaign["schedule"];
        for (member, expected_secs) in [("startTime", secs), ("endTime", secs + 3_600)] {
            let expected = DateTime::from_secs_and_nanos(expected_secs, nanos);
            let actual = date_time_member(schedule, member, case);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member} to report {expected:?}, got {actual:?}"
            );
        }
    }
}

/// `OutboundRequest$expirationTime` is read as a date-time string: the batch takes every
/// rendering in the table and the record it writes holds the instant that text names.
#[tokio::test]
async fn a_dial_request_expiration_is_read_as_a_date_time_string() {
    let (router, engine) = router_with_engine();
    let campaign = running_campaign(&router, REGION, "date-time-dial-instance").await;

    let cases = instants();
    let requests: Vec<Value> = cases
        .iter()
        .enumerate()
        .map(|(row, (_, secs, nanos))| {
            json!({
                "clientToken": format!("dial-{row}"),
                "expirationTime": wire_text(*secs, *nanos),
                "channelSubtypeParameters": {"telephony": {
                    "destinationPhoneNumber": "+15555550100",
                    "attributes": {}
                }},
            })
        })
        .collect();
    take_all(
        &router,
        REGION,
        &campaign,
        "outbound-requests",
        "outboundRequests",
        requests,
    )
    .await;

    for (row, (case, secs, nanos)) in cases.iter().enumerate() {
        let token = format!("dial-{row}");
        let expected = DateTime::from_secs_and_nanos(*secs, *nanos);
        let actual = stored_dial_expiration(&engine, &campaign, &token).unwrap_or_else(|| {
            panic!("case {case:?}: expected the dial buffer to hold a record under {token:?}")
        });
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the record to hold the instant the date-time string \
             named, {expected:?}, got {actual:?}"
        );
    }
}

/// `ProfileOutboundRequest$expirationTime` is read the same way, through the other batch
/// operation — and a request that carries none stores none, so the read is of the member
/// the request sent and not of a value the handler supplies.
#[tokio::test]
async fn a_profile_request_expiration_is_read_as_a_date_time_string() {
    let (router, engine) = router_with_engine();
    let campaign = running_campaign(&router, REGION, "date-time-profile-instance").await;

    // `ProfileId`'s @pattern is `^[a-f0-9]{32}$`, so each row names a profile of exactly
    // 32 hex characters.
    let profile_of = |row: usize| -> String { format!("{:0>31}{row:x}", "abcdef0123456789abcdef") };

    let cases = instants();
    let mut requests: Vec<Value> = cases
        .iter()
        .enumerate()
        .map(|(row, (_, secs, nanos))| {
            json!({
                "clientToken": format!("profile-{row}"),
                "profileId": profile_of(row),
                "expirationTime": wire_text(*secs, *nanos),
            })
        })
        .collect();
    // The member is OPTIONAL, so one row leaves it out altogether.
    requests.push(json!({
        "clientToken": "profile-without-expiration",
        "profileId": profile_of(cases.len()),
    }));
    take_all(
        &router,
        REGION,
        &campaign,
        "profile-outbound-requests",
        "profileOutboundRequests",
        requests,
    )
    .await;

    for (row, (case, secs, nanos)) in cases.iter().enumerate() {
        let token = format!("profile-{row}");
        let expected = DateTime::from_secs_and_nanos(*secs, *nanos);
        let actual = stored_profile_expiration(&engine, &campaign, &token).unwrap_or_else(|| {
            panic!("case {case:?}: expected the profile buffer to hold a record under {token:?}")
        });
        assert_eq!(
            actual,
            Some(expected),
            "case {case:?}: expected the record to hold the instant the date-time string \
             named, {expected:?}, got {actual:?}"
        );
    }

    let case = "a profile request carrying no expiration";
    let actual = stored_profile_expiration(&engine, &campaign, "profile-without-expiration")
        .unwrap_or_else(|| panic!("case {case:?}: expected the profile buffer to hold a record"));
    assert_eq!(
        actual, None,
        "case {case:?}: expected the record to hold no expiration, got {actual:?}"
    );
}

/// EVERY timestamp member a campaign projection carries is reported as a date-time
/// string, through a second writer of the window and a second reader of it: the form
/// comes from the one seam, not from the three shapes that once declared it themselves.
///
/// The members are every timestamp a campaign reports — the two `Schedule` members a
/// `CreateCampaign` body carried, and `lastModifiedTime`, which no request carries and no
/// hand-written schema ever covered — read back through both projections of a campaign
/// (`DescribeCampaign` and the `ListCampaigns` summary).
#[tokio::test]
async fn every_timestamp_member_a_campaign_reports_is_a_date_time_string() {
    let router = router();

    for (case, secs, nanos) in instants() {
        let window = json!({
            "startTime": wire_text(secs, nanos),
            "endTime": wire_text(secs + 7_200, nanos),
        });
        let id = create_campaign(
            &router,
            REGION,
            "date-time-projection-instance",
            &format!("born-at-{secs}-{nanos}"),
            Some(window),
        )
        .await;

        let described = describe_campaign(&router, REGION, &id, case).await;
        let summary = campaign_summary(&router, REGION, &id, case).await;
        for (read, projection) in [("DescribeCampaign", &described), ("ListCampaigns", &summary)] {
            let case = format!("{case}, projected by {read}");
            for (member, expected_secs) in [("startTime", secs), ("endTime", secs + 7_200)] {
                let expected = DateTime::from_secs_and_nanos(expected_secs, nanos);
                let actual = date_time_member(&projection["schedule"], member, &case);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {member} to report {expected:?}, got {actual:?}"
                );
            }
            // The record's own stamp is a timestamp member of the same model, so it
            // takes the same form — and it is one no request carried.
            date_time_member(projection, "lastModifiedTime", &case);
        }
    }
}

/// The `CampaignSummary` `ListCampaigns` projects for `id`.
async fn campaign_summary(router: &Harness, region: &str, id: &str, case: &str) -> Value {
    let (status, body) = call(
        router,
        region,
        "POST",
        "/v2/campaigns-summary",
        &json!({"maxResults": 50}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCampaigns expected 200, got {status} {body}"
    );
    body["campaignSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListCampaigns returned no list: {body}"))
        .iter()
        .find(|summary| summary["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("case {case:?}: {id} is not in the listing: {body}"))
        .clone()
}
