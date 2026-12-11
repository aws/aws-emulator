// SPDX-License-Identifier: CC0-1.0

//! How many entries one call of a batch operation may carry, end to end over the wire.
//!
//! Every operation of this service that answers PER ENTRY takes its entries in a list
//! member whose own `@length` the model declares, and that maximum is the maximum of the
//! two lists the operation answers with. The rule these cases pin, over each of the three
//! batch operations at once:
//!
//! * a request whose list holds between the member's `@length` minimum and its maximum is
//!   served, and the entries reported back — `successfulRequests` and `failedRequests`
//!   together — are exactly as many as the request carried, so neither answered list ever
//!   holds more than its own modelled maximum;
//! * a request whose list is outside that `@length` is refused as HTTP 400
//!   `ValidationException`, naming the member and the bound it broke, with no per-entry
//!   report at all.
//!
//! The bound is read off the MEMBER each operation declares it on, not off a figure shared
//! across the service: a batch of 25 entries is within `GetCampaignStateBatch`'s and
//! `PutOutboundRequestBatch`'s lists and past `PutProfileOutboundRequestBatch`'s, so the
//! rows below span a size each operation answers differently.

use serde_json::{json, Value};

// One harness per crate: the routing header, the router under test and the
// request/response plumbing live in `tests/all/common.rs`.
use super::common::{
    call, create_campaign_with, drive_lifecycle, error_code, error_message, instant, router,
    Harness,
};

/// One batch operation of this service: how a request of it is addressed, the member its
/// entries arrive in, the `@length` the model declares on THAT member, and how one
/// well-formed entry of its own shape is built.
struct Batch {
    operation: &'static str,
    method: &'static str,
    /// The request line, given the campaign the case created (ignored by an operation
    /// whose request names no campaign).
    uri: fn(&str) -> String,
    member: &'static str,
    /// The `@length` minimum and maximum of the member named above, from
    /// `smithy_query(query="operation", operation="<operation>")`:
    /// `GetCampaignStateBatch$campaignIds` 1..25, `PutOutboundRequestBatch$outboundRequests`
    /// 1..25 and `PutProfileOutboundRequestBatch$profileOutboundRequests` 1..20 — the same
    /// maxima the output lists of each carry.
    min: usize,
    max: usize,
    /// Whether the request is addressed to a campaign, which must be `Running` for a batch
    /// of outbound requests to be taken at all.
    needs_campaign: bool,
    /// One entry of this operation's list, built from a per-case prefix and the entry's
    /// position so no two entries of a run collide.
    entry: fn(&str, usize) -> Value,
}

/// One campaign id of a `GetCampaignStateBatch` request: within `CampaignId`'s modelled
/// `@length` 1..256 and `@pattern ^[-:/a-zA-Z0-9]+$`, and naming no campaign in the region
/// these cases drive, so an admitted id is answered as a per-id failure.
fn campaign_id_entry(_prefix: &str, index: usize) -> Value {
    json!(format!("{index:012}"))
}

/// One telephony dial request: the members `OutboundRequest` requires, with an expiration
/// far enough ahead that the clock cannot pass it mid-case.
fn dial_entry(prefix: &str, index: usize) -> Value {
    json!({
        "clientToken": format!("{prefix}-{index}"),
        "expirationTime": instant(3_600.0),
        "channelSubtypeParameters": {
            "telephony": {"destinationPhoneNumber": "+15555550100", "attributes": {}}
        }
    })
}

/// One profile outbound request: `clientToken` and `profileId` are the members
/// `ProfileOutboundRequest` requires, the `profileId` within that member's modelled
/// `^[a-f0-9]{32}$` pattern.
fn profile_entry(prefix: &str, index: usize) -> Value {
    json!({
        "clientToken": format!("{prefix}-{index}"),
        "profileId": "0123456789abcdef0123456789abcdef",
        "expirationTime": instant(3_600.0)
    })
}

/// Every operation of this service that answers per entry of a submitted list.
const BATCHES: &[Batch] = &[
    Batch {
        operation: "GetCampaignStateBatch",
        method: "POST",
        uri: |_campaign| "/v2/campaigns-state".to_string(),
        member: "campaignIds",
        min: 1,
        max: 25,
        needs_campaign: false,
        entry: campaign_id_entry,
    },
    Batch {
        operation: "PutOutboundRequestBatch",
        method: "PUT",
        uri: |campaign| format!("/v2/campaigns/{campaign}/outbound-requests"),
        member: "outboundRequests",
        min: 1,
        max: 25,
        needs_campaign: true,
        entry: dial_entry,
    },
    Batch {
        operation: "PutProfileOutboundRequestBatch",
        method: "PUT",
        uri: |campaign| format!("/v2/campaigns/{campaign}/profile-outbound-requests"),
        member: "profileOutboundRequests",
        min: 1,
        max: 20,
        needs_campaign: true,
        entry: profile_entry,
    },
];

/// The sizes every batch operation is driven at: both published ends of each member's
/// `@length`, one short of the minimum, one past each maximum, and the size that is inside
/// one operation's bound and past another's.
const SIZES: [usize; 6] = [0, 1, 20, 21, 25, 26];

/// The entries a response reports, successful and failed together — how many of each, so a
/// failing assertion says which list carried what.
fn reported(response: &Value) -> (usize, usize) {
    (
        entries(response, "successfulRequests"),
        entries(response, "failedRequests"),
    )
}

/// How many entries one answered list carries, zero when the response carries no such list.
fn entries(response: &Value, list: &str) -> usize {
    response
        .get(list)
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// A `Running` campaign on `instance`, so a batch of outbound requests addressed to it is
/// weighed on its size rather than on the campaign's state.
async fn running_campaign(router: &Harness, region: &str, instance: &str, name: &str) -> String {
    let id = create_campaign_with(router, region, instance, name, json!({})).await;
    drive_lifecycle(router, region, &id, &["start"], name).await;
    id
}

/// Each batch operation holds its request list to the `@length` its own member declares:
/// a size the member admits is answered per entry, and a size outside it is refused as a
/// bad request naming that member and that bound, with nothing reported per entry.
#[tokio::test]
async fn every_batch_holds_its_request_list_to_its_own_modelled_length() {
    let region = "us-west-2";
    let instance = "batch-list-bounds";
    let router = router();

    for batch in BATCHES {
        let campaign = if batch.needs_campaign {
            running_campaign(
                &router,
                region,
                instance,
                &format!("bounds-{}", batch.operation),
            )
            .await
        } else {
            String::new()
        };
        let uri = (batch.uri)(&campaign);

        for size in SIZES {
            let case = format!("{} with {size} entries", batch.operation);
            // The entry prefix is what keeps one run's client tokens apart from another's,
            // and it only uses characters `ClientToken`'s `@pattern` admits.
            let prefix = format!("{}-{size}", batch.member);
            let sent: Vec<Value> = (0..size)
                .map(|index| (batch.entry)(&prefix, index))
                .collect();
            let body = json!({batch.member: sent});
            let (status, answered) = call(&router, region, batch.method, &uri, &body).await;

            if size < batch.min || size > batch.max {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {answered}"
                );
                assert!(
                    error_code(&answered).ends_with("ValidationException"),
                    "case {case:?}: expected ValidationException, got {} {answered}",
                    error_code(&answered)
                );
                let bound = if size < batch.min {
                    format!("must have length greater than or equal to {}", batch.min)
                } else {
                    format!("must have length less than or equal to {}", batch.max)
                };
                let message = error_message(&answered);
                assert!(
                    message.contains(&format!("at '{}'", batch.member))
                        && message.contains(&bound),
                    "case {case:?}: expected the refusal to name {:?} and {bound:?}, got \
                     {message:?}",
                    batch.member
                );
                assert_eq!(
                    reported(&answered),
                    (0, 0),
                    "case {case:?}: expected a refusal to report no entries, got {answered}"
                );
                continue;
            }

            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {answered}"
            );
            let (successful, failed) = reported(&answered);
            // One entry per entry sent, and the request list's own bound is what keeps that
            // count inside each answered list's modelled `@length` maximum.
            assert_eq!(
                successful + failed,
                size,
                "case {case:?}: expected {size} entries reported, none past the answered \
                 lists' maximum of {}, got {successful} successful and {failed} failed",
                batch.max
            );
        }
    }
}
