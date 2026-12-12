// SPDX-License-Identifier: CC0-1.0

//! How `PutEventConfiguration` words the refusal of a trail-level call that states no
//! configuration to apply, driven end to end over the wire through the shared harness
//! (`tests/all/emulator.rs`).
//!
//! THE RULE UNDER TEST: the refusal carries the service's OWN fixed sentence for that
//! class of invalid parameter — `Parameter is invalid`
//! (`state::MISSING_TRAIL_CONFIGURATION_MESSAGE`) — as the WHOLE message, with no part
//! of the request interpolated into it: not the member the request left out, not the
//! trail it addressed, not any value it carried. So a client or test matching the
//! service's wording sees one sentence for the class however the request was written.
//!
//! The rows span what the rule generalises over: the trail the call addresses (one
//! that exists, one that does not, one homed in another Region, one whose name is not
//! a trail name at all) and the form the identifier takes (bare name, trail ARN) —
//! the parameters of the request are judged before the trail is resolved, so every row
//! reaches the same refusal, and none of them puts its own subject in the sentence.

use serde_json::json;

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::MISSING_TRAIL_CONFIGURATION_MESSAGE;

use super::emulator::{Emulator, HOME_REGION};

/// The status this refusal is answered with: `InvalidParameterException` and the
/// recorded `ValidationException` the service answers these parameter refusals with
/// are both HTTP 400.
const REFUSED_STATUS: u16 = 400;

/// A Region other than [`HOME_REGION`], for the row whose trail is homed elsewhere.
const OTHER_REGION: &str = "us-west-2";

/// The bucket the trails deliver to; the harness records it for the call.
const BUCKET: &str = "trail-configuration-refusal-logs";

/// The ARN a trail called `name` carries in `region`.
fn trail_arn(region: &str, name: &str) -> String {
    format!(
        "arn:aws:cloudtrail:{region}:{}:trail/{name}",
        engine::emulator_account_id()
    )
}

/// RULE: the refusal of a trail-level call that states no configuration is one fixed
/// sentence, whatever trail the call addressed and whatever form it addressed it in.
#[tokio::test]
async fn the_missing_trail_configuration_refusal_is_one_fixed_sentence() {
    let emulator = Emulator::new();
    for (region, name) in [(HOME_REGION, "refusal-here"), (OTHER_REGION, "refusal-there")] {
        emulator
            .call_in(
                "CreateTrail",
                region,
                &json!({ "Name": name, "S3BucketName": BUCKET }),
            )
            .await
            .expect_ok(&format!("CreateTrail {name} in {region}"));
    }

    let rows: Vec<(&str, String)> = vec![
        ("a stored trail by its name", "refusal-here".to_string()),
        (
            "a stored trail by its ARN",
            trail_arn(HOME_REGION, "refusal-here"),
        ),
        ("a trail no name carries", "absent-trail".to_string()),
        (
            "a trail homed in another Region",
            "refusal-there".to_string(),
        ),
        (
            "a trail addressed by another Region's ARN",
            trail_arn(OTHER_REGION, "refusal-there"),
        ),
        ("a name that is not a trail name", "192.168.5.4".to_string()),
        ("a name ending in a dash", "trailing-dash-".to_string()),
    ];

    for (case, identifier) in rows {
        let reply = emulator
            .call("PutEventConfiguration", &json!({ "TrailName": identifier }))
            .await;
        assert_eq!(
            reply.status, REFUSED_STATUS,
            "case {case:?}: expected HTTP {REFUSED_STATUS}, got {reply:?}"
        );
        assert_eq!(
            reply.message(),
            MISSING_TRAIL_CONFIGURATION_MESSAGE,
            "case {case:?}: expected the refusal {MISSING_TRAIL_CONFIGURATION_MESSAGE:?}, \
             got {:?}",
            reply.message()
        );
        // Nothing of the request reaches the sentence: neither the subject it
        // addressed nor the member it left out.
        for absent in [identifier.as_str(), "AggregationConfigurations", "TrailName"] {
            assert!(
                !reply.message().contains(absent),
                "case {case:?}: the refusal must not name {absent:?}, got {:?}",
                reply.message()
            );
        }
    }
}

/// The same rule, pinned as the literal text a client reads off the wire, so a change
/// to the constant cannot silently reword the refusal.
#[tokio::test]
async fn the_refusal_carries_the_services_own_wording() {
    let emulator = Emulator::new();
    emulator
        .call(
            "CreateTrail",
            &json!({ "Name": "refusal-wording", "S3BucketName": BUCKET }),
        )
        .await
        .expect_ok("CreateTrail");
    let reply = emulator
        .call(
            "PutEventConfiguration",
            &json!({ "TrailName": "refusal-wording" }),
        )
        .await;
    assert_eq!(
        (reply.status, reply.message()),
        (REFUSED_STATUS, "Parameter is invalid"),
        "case \"a trail with no configuration\": expected HTTP {REFUSED_STATUS} and the \
         service's own sentence, got {reply:?}"
    );
}
