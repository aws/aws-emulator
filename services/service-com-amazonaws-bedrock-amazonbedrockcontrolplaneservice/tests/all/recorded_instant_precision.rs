// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION an instant this service recorded is reported at.
//!
//! # The rule under test
//!
//! An instant this service writes onto a record is reported at WHOLE MILLISECONDS: an
//! Amazon Bedrock control-plane record holds its instants at millisecond resolution, so
//! every `@timestampFormat("date-time")` member reporting one carries a UTC RFC 3339 instant
//! with at most three fractional-second digits — never the finer resolution of the clock the
//! instant was read from, which a strict RFC 3339 reader either refuses or silently shortens.
//! Because every such member projects its instant through the one seam
//! (`crate::state::date_time`), the rule holds for the create, the read and the listing of a
//! resource alike, and the three report one text for one instant.
//!
//! # What the tables below generalise over
//!
//! 1. The projection itself, over sub-second offsets spanning the span a millisecond
//!    truncation can move: none at all, a single nanosecond, one nanosecond short of a
//!    millisecond, exactly a millisecond, a millisecond and a half, the offset the recorded
//!    instance carried, and one nanosecond short of a whole second.
//! 2. The reported members end to end, over two resource families (an Automated Reasoning
//!    policy with a version cut from it, and a guardrail) and the three views of each — the
//!    write that minted it, the read of it, and the listing it appears in — so a member
//!    reporting `createdAt` and one reporting `updatedAt` are both covered wherever they are
//!    served.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use bedrock::ops::types::date_time_wire::date_time_text;
use bedrock::state::date_time;

use crate::support::{emulator, label, Emulator, Reply};

/// The most fractional-second digits a reported instant may carry: a `date-time` instant of
/// an Amazon Bedrock control-plane record is written at millisecond resolution.
const MILLISECOND_DIGITS: usize = 3;

/// Nanoseconds in one millisecond, the resolution a recorded instant is reported at.
const NANOS_PER_MILLISECOND: u32 = 1_000_000;

/// The fractional-second digits of an RFC 3339 instant, empty when it carries none.
fn fraction_of(instant: &str) -> &str {
    instant
        .strip_suffix('Z')
        .unwrap_or(instant)
        .split_once('.')
        .map_or("", |(_, fraction)| fraction)
}

/// Assert `text` is a UTC RFC 3339 instant whose fraction is millisecond-or-coarser, and
/// hand it back so a caller can compare two views of one instant.
fn assert_millisecond_instant(case: &str, text: &str) {
    assert!(
        text.ends_with('Z'),
        "case {case}: a date-time member reports a UTC instant, got {text:?}"
    );
    ::aws_smithy_types::DateTime::from_str(text, ::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case}: {text:?} does not parse as an RFC 3339 date-time: {error}")
        });
    let fraction = fraction_of(text);
    assert!(
        fraction.len() <= MILLISECOND_DIGITS && fraction.bytes().all(|byte| byte.is_ascii_digit()),
        "case {case}: expected at most {MILLISECOND_DIGITS} fractional-second digits, got \
         {fraction:?} in {text:?}"
    );
}

// ---------------------------------------------------------------------------------------
// 1. The projection a recorded instant is reported through.
// ---------------------------------------------------------------------------------------

/// One row of the projection table: a sub-second offset a clock can hand the service, and
/// what the millisecond truncation of it is.
struct OffsetCase {
    /// What the row contributes: the sub-second offset it stands for.
    case: &'static str,
    /// The nanoseconds past the whole second the recorded instant carries.
    nanos: u32,
    /// The whole milliseconds the reported instant must carry.
    millis: u32,
}

const OFFSET_CASES: &[OffsetCase] = &[
    OffsetCase {
        case: "a whole second",
        nanos: 0,
        millis: 0,
    },
    OffsetCase {
        case: "a single nanosecond",
        nanos: 1,
        millis: 0,
    },
    OffsetCase {
        case: "one nanosecond short of a millisecond",
        nanos: 999_999,
        millis: 0,
    },
    OffsetCase {
        case: "exactly one millisecond",
        nanos: 1_000_000,
        millis: 1,
    },
    OffsetCase {
        case: "a millisecond and a half",
        nanos: 1_500_000,
        millis: 1,
    },
    OffsetCase {
        case: "a sub-second offset a wall clock hands over",
        nanos: 330_251_714,
        millis: 330,
    },
    OffsetCase {
        case: "one nanosecond short of a whole second",
        nanos: 999_999_999,
        millis: 999,
    },
];

/// The whole seconds the rows are placed at: any instant after the epoch does, and a fixed
/// one keeps the table independent of the host's clock.
const AT_SECONDS: u64 = 1_730_743_341;

#[test]
fn a_recorded_instant_is_projected_at_whole_milliseconds() {
    for row in OFFSET_CASES {
        let case = row.case;
        let recorded = SystemTime::UNIX_EPOCH + Duration::new(AT_SECONDS, row.nanos);
        let reported = date_time(recorded);
        assert_eq!(
            reported.secs(),
            i64::try_from(AT_SECONDS).expect("the row's second fits a wire timestamp"),
            "case {case}: truncating to milliseconds must not move the whole second, got {}",
            reported.secs()
        );
        assert_eq!(
            reported.subsec_nanos(),
            row.millis * NANOS_PER_MILLISECOND,
            "case {case}: expected {} whole milliseconds past the second, got {} nanoseconds",
            row.millis,
            reported.subsec_nanos()
        );
        let text = date_time_text(&reported)
            .unwrap_or_else(|error| panic!("case {case}: the instant must render: {error}"));
        assert_millisecond_instant(case, &text);
    }
}

// ---------------------------------------------------------------------------------------
// 2. The members that report a recorded instant, end to end.
// ---------------------------------------------------------------------------------------

async fn create_policy(emu: &Emulator, name: &str) -> Reply {
    emu.call(
        "POST",
        "/automated-reasoning-policies",
        Some(json!({ "name": name })),
    )
    .await
}

async fn create_policy_version(emu: &Emulator, policy_arn: &str, definition_hash: &str) -> Reply {
    emu.call(
        "POST",
        &format!(
            "/automated-reasoning-policies/{}/versions",
            label(policy_arn)
        ),
        Some(json!({ "lastUpdatedDefinitionHash": definition_hash })),
    )
    .await
}

async fn get_policy(emu: &Emulator, policy_arn: &str) -> Reply {
    emu.call(
        "GET",
        &format!("/automated-reasoning-policies/{}", label(policy_arn)),
        None,
    )
    .await
}

async fn list_policies(emu: &Emulator) -> Reply {
    emu.call("GET", "/automated-reasoning-policies", None).await
}

/// The listing row whose `name` member carries `value`, panicking when the listing holds
/// none.
fn row_named(case: &str, listing: &Reply, member: &str, rows: &str, value: &str) -> Value {
    listing
        .get(rows)
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get(member).and_then(Value::as_str) == Some(value))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!("case {case}: the listing must carry the row {value:?}, got {:?}", listing.body)
        })
}

/// The string member `name` of a listing row.
fn row_text(case: &str, row: &Value, name: &str) -> String {
    row.get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case}: the row must carry {name}, got {row:?}"))
        .to_string()
}

#[tokio::test]
async fn an_automated_reasoning_policy_reports_its_instants_at_millisecond_resolution() {
    let emu = emulator();
    // Rows differ in the name the policy is created under, so each one is a separate record
    // minted at its own instant.
    for name in ["instant probe one", "instant-probe-two", "instant_probe_3"] {
        let created = create_policy(&emu, name).await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
            created.status, created.body
        );
        let policy_arn = created.text("policyArn");
        let definition_hash = created.text("definitionHash");

        let read = get_policy(&emu, &policy_arn).await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: GetAutomatedReasoningPolicy must answer 200, got {} {:?}",
            read.status, read.body
        );
        let listing = list_policies(&emu).await;
        assert_eq!(
            listing.status, 200,
            "case {name:?}: ListAutomatedReasoningPolicies must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        let summary = row_named(
            name,
            &listing,
            "policyArn",
            "automatedReasoningPolicySummaries",
            &policy_arn,
        );

        for member in ["createdAt", "updatedAt"] {
            let written = created.text(member);
            let reported = read.text(member);
            let listed = row_text(name, &summary, member);
            for (view, text) in [
                ("CreateAutomatedReasoningPolicy", &written),
                ("GetAutomatedReasoningPolicy", &reported),
                ("ListAutomatedReasoningPolicies", &listed),
            ] {
                assert_millisecond_instant(&format!("{name:?} / {view} / {member}"), text);
            }
            assert!(
                written == reported && reported == listed,
                "case {name:?} / {member}: the write, the read and the listing report one \
                 instant, got {written:?}, {reported:?} and {listed:?}"
            );
        }

        // A numbered version is a second record of the same family, cut at its own instant
        // and reported by the same listing.
        let version = create_policy_version(&emu, &policy_arn, &definition_hash).await;
        assert_eq!(
            version.status, 200,
            "case {name:?}: CreateAutomatedReasoningPolicyVersion must answer 200, got {} {:?}",
            version.status, version.body
        );
        assert_millisecond_instant(
            &format!("{name:?} / CreateAutomatedReasoningPolicyVersion / createdAt"),
            &version.text("createdAt"),
        );
        let versioned = format!("{policy_arn}:{}", version.text("version"));
        let version_listing = emu
            .call(
                "GET",
                &format!("/automated-reasoning-policies?policyArn={}", label(&versioned)),
                None,
            )
            .await;
        assert_eq!(
            version_listing.status, 200,
            "case {name:?}: the filtered listing must answer 200, got {} {:?}",
            version_listing.status, version_listing.body
        );
        let version_summary = row_named(
            name,
            &version_listing,
            "policyArn",
            "automatedReasoningPolicySummaries",
            &versioned,
        );
        for member in ["createdAt", "updatedAt"] {
            let listed = row_text(name, &version_summary, member);
            assert_millisecond_instant(
                &format!("{name:?} / ListAutomatedReasoningPolicies version / {member}"),
                &listed,
            );
        }
        assert_eq!(
            row_text(name, &version_summary, "createdAt"),
            version.text("createdAt"),
            "case {name:?}: the listing reports the instant the version was cut at"
        );
    }
}

#[tokio::test]
async fn a_guardrail_reports_its_instants_at_millisecond_resolution() {
    let emu = emulator();
    // A SECOND resource family served by the same projection, so the rule is not read off
    // one resource's handlers: rows differ in the guardrail's name.
    for name in ["instant-probe-a", "instant-probe-b"] {
        let created = emu
            .create(json!({
                "name": name,
                "blockedInputMessaging": "blocked in",
                "blockedOutputsMessaging": "blocked out",
            }))
            .await;
        assert_eq!(
            created.status, 202,
            "case {name:?}: CreateGuardrail must answer 202, got {} {:?}",
            created.status, created.body
        );
        let guardrail_id = created.text("guardrailId");
        assert_millisecond_instant(
            &format!("{name:?} / CreateGuardrail / createdAt"),
            &created.text("createdAt"),
        );

        let read = emu.get(&guardrail_id, None).await;
        assert_eq!(
            read.status, 200,
            "case {name:?}: GetGuardrail must answer 200, got {} {:?}",
            read.status, read.body
        );
        let listing = emu.list("").await;
        assert_eq!(
            listing.status, 200,
            "case {name:?}: ListGuardrails must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        let summary = row_named(name, &listing, "id", "guardrails", &guardrail_id);
        for member in ["createdAt", "updatedAt"] {
            let reported = read.text(member);
            let listed = row_text(name, &summary, member);
            for (view, text) in [("GetGuardrail", &reported), ("ListGuardrails", &listed)] {
                assert_millisecond_instant(&format!("{name:?} / {view} / {member}"), text);
            }
            assert_eq!(
                reported, listed,
                "case {name:?} / {member}: the read and the listing report one instant"
            );
        }
    }
}
