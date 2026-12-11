// SPDX-License-Identifier: CC0-1.0

//! The membership half of the Security IR emulator, end to end over `restJson1`:
//! `CreateMembership`, `GetMembership`, and the finding-lifecycle metrics scoped to a
//! membership.
//!
//! The rule under test: `CreateMembership` mints and STORES a membership, `GetMembership`
//! projects that stored record, and `GetFindingMetrics` answers with the sum of the
//! membership's stored day tallies over the INCLUSIVE, day-aligned UTC window the request
//! names — one member of `GetFindingMetricsResponse` per counter, the three members the
//! model declares optional included.
//!
//! So the tables below are rows that differ along what the rule generalises over: for the
//! stored record, `membershipName` at both of its length bounds, an incident response team
//! at both of its element bounds, `optInFeatures` enabled, disabled and absent,
//! organization-wide and account-only coverage, tags present and absent, and two signing
//! regions; for the metrics, windows that cover one tallied day, several, every one of
//! them, none of them, and a window whose end is earlier in the SAME UTC day than its
//! start. Every bound and value set a row names comes from this service's model
//! (`smithy_query(query="operation", operation="CreateMembership,GetMembership,GetFindingMetrics")`
//! and `smithy_query(query="shape", shape="GetFindingMetricsResponse,MembershipStatus,CustomerType,CommunicationType")`).
//!
//! A real membership's finding tallies are filled by AWS from Security Hub and GuardDuty
//! findings, and no operation this service models ingests one, so the non-zero rows seed
//! them through the shared engine — state, never a response — and then assert what the
//! wire reports for them.

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_securityir_securityincidentresponse::state::{
    utc_day, ComAmazonawsSecurityirSecurityincidentresponseState, FindingTally,
    CUSTOMER_TYPE_ORGANIZATION, CUSTOMER_TYPE_STANDALONE, MEMBERSHIP_STATUS_ACTIVE,
};

use super::{Emulator, ACCOUNT_ID};

/// The region most rows here sign into. Which region a membership is created in changes
/// only the region segment of its ARN, which the table's other region pins.
const REGION: &str = "us-east-1";

/// Every member `GetFindingMetricsResponse` declares as **required**, from
/// `smithy_query(query="shape", shape="GetFindingMetricsResponse")`.
const REQUIRED_METRIC_MEMBERS: &[&str] = &[
    "findingsIngestedSecurityHub",
    "findingsIngestedGuardDuty",
    "findingsTriaged",
    "findingsTriagedFalsePositive",
    "findingsInvestigated",
    "findingsInvestigatedFalsePositive",
    "findingsEscalated",
    "findingsEscalatedFalsePositive",
    "findingsTruePositive",
    "findingsInvestigatedInProgress",
    "findingsEscalatedInProgress",
];

/// The members the same shape declares OPTIONAL: additive counters the model documents as
/// omitted only by a producer that does not tally them. This one tallies all three, so it
/// reports all three.
const OPTIONAL_METRIC_MEMBERS: &[&str] = &[
    "totalFindingsInvestigated",
    "findingsTriagedInProgress",
    "postureFindings",
];

/// `membershipId` satisfies `MembershipId`'s `^m-[a-z0-9]{10,32}$`, and so the
/// `membership/m-[a-z0-9]{10,32}` tail of `MembershipArn` as well.
fn is_membership_id(value: &str) -> bool {
    let Some(tail) = value.strip_prefix("m-") else {
        return false;
    };
    (12..=34).contains(&value.len())
        && (10..=32).contains(&tail.len())
        && tail
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// One incident responder, whose every member satisfies `IncidentResponder`'s declared
/// lengths, pattern and `CommunicationType` value set.
fn responder(index: usize) -> Value {
    json!({
        "name": format!("Responder {index:02}"),
        "jobTitle": "Security Engineer",
        "email": format!("responder{index:02}@example.com"),
        "communicationPreferences": ["Case Created", "Membership Created"],
    })
}

/// A team of `size` distinct responders — `IncidentResponseTeam` is a `@uniqueItems` list
/// of 2..10 members.
fn team(size: usize) -> Value {
    Value::Array((0..size).map(responder).collect())
}

/// A string of `len` copies of `fill`, for a member tested at one of its length bounds.
fn string_of(len: usize, fill: char) -> String {
    std::iter::repeat_n(fill, len).collect()
}

/// `at`, written the way `restJson1` binds a `@httpQuery` timestamp: the `date-time`
/// format, percent-encoded so its colons reach the query string intact.
fn query_timestamp(at: &str) -> String {
    at.replace(':', "%3A")
}

/// The UTC day `at` falls in, parsed with the service's own timestamp reader so the test
/// does no calendar arithmetic of its own.
fn day_of(at: &str) -> i64 {
    utc_day(DateTime::from_str(at, Format::DateTime).expect("a date-time timestamp"))
}

/// A day tally whose fourteen counters are all DISTINCT, so a response that reports one
/// counter under another member's name cannot pass, and whose `offset` tells two seeded
/// days apart.
///
/// `totalFindingsInvestigated` is above `findingsInvestigated` in every row, which is the
/// relation the model documents between them: the deduplicated origin findings are a
/// subset of every finding attached to an investigation.
fn distinct_tally(offset: i64) -> FindingTally {
    FindingTally {
        ingested_security_hub: offset + 101,
        ingested_guard_duty: offset + 102,
        triaged: offset + 103,
        triaged_false_positive: offset + 104,
        triaged_in_progress: offset + 105,
        posture: offset + 106,
        total_investigated: offset + 307,
        investigated: offset + 108,
        investigated_false_positive: offset + 109,
        investigated_in_progress: offset + 110,
        escalated: offset + 111,
        escalated_false_positive: offset + 112,
        escalated_in_progress: offset + 113,
        true_positive: offset + 114,
    }
}

/// The modelled member each counter of a tally answers, written out here rather than read
/// off the code under test.
fn members_of(tally: &FindingTally) -> Vec<(&'static str, i64)> {
    vec![
        ("findingsIngestedSecurityHub", tally.ingested_security_hub),
        ("findingsIngestedGuardDuty", tally.ingested_guard_duty),
        ("findingsTriaged", tally.triaged),
        ("findingsTriagedFalsePositive", tally.triaged_false_positive),
        ("findingsTriagedInProgress", tally.triaged_in_progress),
        ("postureFindings", tally.posture),
        ("totalFindingsInvestigated", tally.total_investigated),
        ("findingsInvestigated", tally.investigated),
        (
            "findingsInvestigatedFalsePositive",
            tally.investigated_false_positive,
        ),
        (
            "findingsInvestigatedInProgress",
            tally.investigated_in_progress,
        ),
        ("findingsEscalated", tally.escalated),
        (
            "findingsEscalatedFalsePositive",
            tally.escalated_false_positive,
        ),
        ("findingsEscalatedInProgress", tally.escalated_in_progress),
        ("findingsTruePositive", tally.true_positive),
    ]
}

/// What a window covering `days` owes, member by member: each member's counter summed
/// over those days, and zero for a window that covers none.
fn expected_members(days: &[FindingTally]) -> Vec<(&'static str, i64)> {
    let mut expected: Vec<(&'static str, i64)> = members_of(&FindingTally::default())
        .into_iter()
        .map(|(member, _)| (member, 0))
        .collect();
    for day in days {
        for (slot, (member, value)) in expected.iter_mut().zip(members_of(day)) {
            assert_eq!(slot.0, member, "the member order is the same for every tally");
            slot.1 += value;
        }
    }
    expected
}

/// One row of the stored-record table: a whole `CreateMembership` request, and what the
/// membership it mints must carry when it is read back.
struct MembershipRow {
    case: &'static str,
    region: &'static str,
    body: Value,
    /// The `CustomerType` the stored membership carries: a membership covering the whole
    /// organization is an organization customer, one covering only the account that asked
    /// for it is standalone.
    customer_type: &'static str,
    /// The coverage the stored membership carries — the submitted value, or
    /// `coverEntireOrganization`'s modelled `@default` of `true` when the request omits
    /// it.
    cover_entire_organization: bool,
}

/// The stored-record table.
fn membership_table() -> Vec<MembershipRow> {
    vec![
        MembershipRow {
            case: "a name at its length minimum, the smallest team, organization-wide coverage",
            region: REGION,
            body: json!({
                "membershipName": string_of(3, 'a'),
                "incidentResponseTeam": team(2),
                "coverEntireOrganization": true,
            }),
            customer_type: CUSTOMER_TYPE_ORGANIZATION,
            cover_entire_organization: true,
        },
        MembershipRow {
            case: "a name at its length maximum, the largest team, account-only coverage",
            region: "eu-west-1",
            body: json!({
                "membershipName": string_of(50, 'b'),
                "incidentResponseTeam": team(10),
                "optInFeatures": [{"featureName": "Triage", "isEnabled": true}],
                "tags": {"env": "test", "owner": "security"},
                "coverEntireOrganization": false,
            }),
            customer_type: CUSTOMER_TYPE_STANDALONE,
            cover_entire_organization: false,
        },
        MembershipRow {
            case: "a mid-sized team, the Triage feature switched off, coverage left unstated",
            region: REGION,
            body: json!({
                "membershipName": "Mid-sized membership",
                "incidentResponseTeam": team(3),
                "optInFeatures": [{"featureName": "Triage", "isEnabled": false}],
            }),
            customer_type: CUSTOMER_TYPE_ORGANIZATION,
            cover_entire_organization: true,
        },
    ]
}

/// Create one membership and return the `membershipId` it minted.
async fn create_membership(emulator: &Emulator, region: &str, body: Value) -> String {
    let (status, answered) = emulator
        .call("POST", "/v1/membership", region, Some(body))
        .await;
    assert_eq!(
        status, 201,
        "case \"create a membership\": expected HTTP 201, got {status} with {answered:?}"
    );
    answered["membershipId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case \"create a membership\": expected a membershipId, got {answered:?}")
        })
        .to_string()
}

/// Read one membership back.
async fn get_membership(emulator: &Emulator, region: &str, membership_id: &str) -> (u16, Value) {
    emulator
        .call("GET", &format!("/v1/membership/{membership_id}"), region, None)
        .await
}

/// Ask for one membership's finding metrics over the window `[start, end]`.
async fn get_finding_metrics(
    emulator: &Emulator,
    region: &str,
    membership_id: &str,
    start: &str,
    end: &str,
) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!(
                "/v1/membership/{membership_id}/finding-metrics?startDate={}&endDate={}",
                query_timestamp(start),
                query_timestamp(end)
            ),
            region,
            None,
        )
        .await
}

/// Seed one UTC day's tally on a stored membership, through the shared engine the service
/// serves from — the way a real service's ingestion fills it.
fn seed_day(emulator: &Emulator, membership_id: &str, day: i64, tally: FindingTally) {
    let state = emulator
        .engine()
        .state::<ComAmazonawsSecurityirSecurityincidentresponseState>();
    let mut state = state.lock();
    let membership = state
        .memberships
        .get_mut(membership_id)
        .unwrap_or_else(|| panic!("the membership {membership_id} this suite created is stored"));
    membership.finding_tallies.insert(day, tally);
}

/// Every submitted member of a created membership is stored, and `GetMembership` projects
/// the stored record — identity, ARN, status, customer type and coverage included.
#[tokio::test]
async fn a_created_membership_is_stored_and_read_back() {
    let emulator = Emulator::new();

    for row in membership_table() {
        let case = row.case;
        let submitted = row.body.clone();
        let membership_id = create_membership(&emulator, row.region, row.body).await;
        assert!(
            is_membership_id(&membership_id),
            "case {case:?}: expected a membershipId matching ^m-[a-z0-9]{{10,32}}$, got \
             {membership_id:?}"
        );

        let (status, read) = get_membership(&emulator, row.region, &membership_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {read:?}"
        );
        assert_eq!(
            read["membershipId"].as_str(),
            Some(membership_id.as_str()),
            "case {case:?}: expected the minted id read back, got {:?}",
            read["membershipId"]
        );
        assert_eq!(
            read["membershipName"], submitted["membershipName"],
            "case {case:?}: expected the submitted membershipName, got {:?}",
            read["membershipName"]
        );
        assert_eq!(
            read["incidentResponseTeam"], submitted["incidentResponseTeam"],
            "case {case:?}: expected the submitted incidentResponseTeam, got {:?}",
            read["incidentResponseTeam"]
        );
        assert_eq!(
            read["optInFeatures"],
            submitted
                .get("optInFeatures")
                .cloned()
                .unwrap_or(Value::Null),
            "case {case:?}: expected the submitted optInFeatures, and none when the request \
             carried none, got {:?}",
            read["optInFeatures"]
        );
        let expected_arn = format!(
            "arn:aws:security-ir:{}:{ACCOUNT_ID}:membership/{membership_id}",
            row.region
        );
        assert_eq!(
            read["membershipArn"].as_str(),
            Some(expected_arn.as_str()),
            "case {case:?}: expected {expected_arn:?}, got {:?}",
            read["membershipArn"]
        );
        assert_eq!(
            read["accountId"].as_str(),
            Some(ACCOUNT_ID),
            "case {case:?}: expected the account this emulator presents, got {:?}",
            read["accountId"]
        );
        assert_eq!(
            read["region"].as_str(),
            Some(row.region),
            "case {case:?}: expected the region the request was signed into, got {:?}",
            read["region"]
        );
        assert_eq!(
            read["membershipStatus"].as_str(),
            Some(MEMBERSHIP_STATUS_ACTIVE),
            "case {case:?}: expected a membership in force, got {:?}",
            read["membershipStatus"]
        );
        assert_eq!(
            read["customerType"].as_str(),
            Some(row.customer_type),
            "case {case:?}: expected {:?}, got {:?}",
            row.customer_type,
            read["customerType"]
        );
        assert_eq!(
            read["membershipAccountsConfigurations"]["coverEntireOrganization"].as_bool(),
            Some(row.cover_entire_organization),
            "case {case:?}: expected the stored coverage, got {:?}",
            read["membershipAccountsConfigurations"]
        );
        // One emulator presents one account, so that is the number of accounts a
        // membership covers — organization-wide coverage included.
        assert_eq!(
            read["numberOfAccountsCovered"].as_i64(),
            Some(1),
            "case {case:?}: expected the accounts this emulator presents to be counted, got {:?}",
            read["numberOfAccountsCovered"]
        );
        assert!(
            read["membershipActivationTimestamp"].is_number(),
            "case {case:?}: expected an activation timestamp, got {:?}",
            read["membershipActivationTimestamp"]
        );
        assert!(
            read["membershipDeactivationTimestamp"].is_null(),
            "case {case:?}: expected no deactivation on a membership in force, got {:?}",
            read["membershipDeactivationTimestamp"]
        );
    }
}

/// Each created membership gets its own id and its own record, and replaying a
/// `clientToken` answers with the id minted the first time instead of minting a second
/// membership.
#[tokio::test]
async fn a_replayed_client_token_mints_no_second_membership() {
    let emulator = Emulator::new();
    let body = |token: &str| {
        json!({
            "clientToken": token,
            "membershipName": "Replayed membership",
            "incidentResponseTeam": team(2),
            "coverEntireOrganization": false,
        })
    };

    let first = create_membership(&emulator, REGION, body("token-one")).await;
    let replay = create_membership(&emulator, REGION, body("token-one")).await;
    let other = create_membership(&emulator, REGION, body("token-two")).await;

    assert_eq!(
        first, replay,
        "case \"the same clientToken twice\": expected the first id back, got {replay:?}"
    );
    assert_ne!(
        first, other,
        "case \"a different clientToken\": expected a second membership, got {other:?}"
    );
    for (case, id) in [("the replayed token", &first), ("the second token", &other)] {
        let (status, read) = get_membership(&emulator, REGION, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the membership {id} to be stored, got {status} with {read:?}"
        );
    }
}

/// A `membershipId` nothing is stored under is refused with the service's modelled
/// `ResourceNotFoundException` (HTTP 404) — never a zeroed success — by every operation
/// that resolves a membership.
#[tokio::test]
async fn an_unknown_membership_id_is_refused_by_every_membership_operation() {
    let emulator = Emulator::new();
    // Stored, so the refusals below are about the id that was asked for and not about an
    // empty store.
    create_membership(
        &emulator,
        REGION,
        json!({
            "membershipName": "A stored membership",
            "incidentResponseTeam": team(2),
            "coverEntireOrganization": true,
        }),
    )
    .await;

    let unknown = "m-zzzzzzzzzz";
    let answers = [
        ("GetMembership", get_membership(&emulator, REGION, unknown).await),
        (
            "GetFindingMetrics",
            get_finding_metrics(
                &emulator,
                REGION,
                unknown,
                "2026-03-01T00:00:00Z",
                "2026-03-31T00:00:00Z",
            )
            .await,
        ),
    ];

    for (case, (status, answered)) in answers {
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404, got {status} with {answered:?}"
        );
        assert_eq!(
            answered["__type"].as_str(),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected the modelled ResourceNotFoundException, got {:?}",
            answered["__type"]
        );
        let expected = format!("No membership found with membershipId {unknown}");
        assert_eq!(
            answered["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {expected:?}, got {:?}",
            answered["message"]
        );
    }
}

/// One row of the window table: the window a request names, and the seeded days it
/// covers.
struct WindowRow {
    case: &'static str,
    start: &'static str,
    end: &'static str,
    /// The offsets of the seeded days the window covers, in [`SEEDED_DAYS`] order.
    covers: &'static [i64],
}

/// The days this suite seeds: a timestamp inside each, and the offset of the tally seeded
/// there.
const SEEDED_DAYS: &[(&str, i64)] = &[
    ("2026-03-01T00:00:00Z", 0),
    ("2026-03-02T12:30:00Z", 1_000),
    ("2026-03-03T23:59:59Z", 2_000),
];

/// The window table: rows differ along how many seeded days the window covers, whether a
/// bound falls on one of them (both bounds are inclusive), and whether the window's end is
/// earlier in the day than its start — which is still one whole day, because the window is
/// day-aligned.
fn window_table() -> Vec<WindowRow> {
    vec![
        WindowRow {
            case: "both bounds inside one seeded day",
            start: "2026-03-01T00:00:00Z",
            end: "2026-03-01T23:59:59Z",
            covers: &[0],
        },
        WindowRow {
            case: "an end earlier in the same UTC day than its start",
            start: "2026-03-02T23:00:00Z",
            end: "2026-03-02T01:00:00Z",
            covers: &[1_000],
        },
        WindowRow {
            case: "two adjacent seeded days",
            start: "2026-03-01T06:00:00Z",
            end: "2026-03-02T06:00:00Z",
            covers: &[0, 1_000],
        },
        WindowRow {
            case: "every seeded day, with both bounds on the outer ones",
            start: "2026-03-01T00:00:00Z",
            end: "2026-03-03T00:00:00Z",
            covers: &[0, 1_000, 2_000],
        },
        WindowRow {
            case: "a window spanning well past every seeded day",
            start: "2026-01-01T00:00:00Z",
            end: "2026-12-31T00:00:00Z",
            covers: &[0, 1_000, 2_000],
        },
        WindowRow {
            case: "a window entirely after the seeded days",
            start: "2026-03-04T00:00:00Z",
            end: "2026-03-10T00:00:00Z",
            covers: &[],
        },
        WindowRow {
            case: "a window entirely before the seeded days",
            start: "2026-02-01T00:00:00Z",
            end: "2026-02-28T00:00:00Z",
            covers: &[],
        },
    ]
}

/// The metrics of a window are the sum of the tallies of the UTC days it covers, member by
/// member — and they are scoped to ONE membership, so a membership nothing tallied reports
/// zero for the same windows.
#[tokio::test]
async fn finding_metrics_sum_the_tallied_days_the_window_covers() {
    let emulator = Emulator::new();
    let tallied = create_membership(
        &emulator,
        REGION,
        json!({
            "membershipName": "A tallied membership",
            "incidentResponseTeam": team(2),
            "coverEntireOrganization": true,
        }),
    )
    .await;
    let untallied = create_membership(
        &emulator,
        REGION,
        json!({
            "membershipName": "An untallied membership",
            "incidentResponseTeam": team(2),
            "coverEntireOrganization": true,
        }),
    )
    .await;
    for (at, offset) in SEEDED_DAYS {
        seed_day(&emulator, &tallied, day_of(at), distinct_tally(*offset));
    }

    for row in window_table() {
        let case = row.case;
        let days: Vec<FindingTally> = row.covers.iter().copied().map(distinct_tally).collect();
        let expected = expected_members(&days);

        let (status, answered) =
            get_finding_metrics(&emulator, REGION, &tallied, row.start, row.end).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {answered:?}"
        );
        for (member, value) in &expected {
            assert_eq!(
                answered[member].as_i64(),
                Some(*value),
                "case {case:?}: expected {member} to be {value}, got {:?}",
                answered[member]
            );
        }
        for member in REQUIRED_METRIC_MEMBERS.iter().chain(OPTIONAL_METRIC_MEMBERS) {
            assert!(
                answered[member].is_i64(),
                "case {case:?}: expected the modelled member {member} to be reported, got {:?}",
                answered[member]
            );
        }
        assert!(
            answered["totalFindingsInvestigated"].as_i64()
                >= answered["findingsInvestigated"].as_i64(),
            "case {case:?}: expected the origin findings to be a subset of every finding \
             attached to an investigation, got {answered:?}"
        );

        let (status, empty) =
            get_finding_metrics(&emulator, REGION, &untallied, row.start, row.end).await;
        assert_eq!(
            status, 200,
            "case {case:?} on a membership nothing tallied: expected HTTP 200, got {status} \
             with {empty:?}"
        );
        for member in REQUIRED_METRIC_MEMBERS.iter().chain(OPTIONAL_METRIC_MEMBERS) {
            assert_eq!(
                empty[member].as_i64(),
                Some(0),
                "case {case:?} on a membership nothing tallied: expected {member} to be 0, got \
                 {:?}",
                empty[member]
            );
        }
    }
}

/// A window whose `endDate` falls in an earlier UTC day than its `startDate` bounds no
/// date range at all, and is refused with the modelled `ValidationException` (HTTP 400) —
/// never served as an empty span.
#[tokio::test]
async fn a_window_whose_end_precedes_its_start_is_refused() {
    let emulator = Emulator::new();
    let membership_id = create_membership(
        &emulator,
        REGION,
        json!({
            "membershipName": "A membership with an inverted window",
            "incidentResponseTeam": team(2),
            "coverEntireOrganization": true,
        }),
    )
    .await;

    let rows = [
        (
            "an end one day before its start",
            "2026-03-02T00:00:00Z",
            "2026-03-01T00:00:00Z",
        ),
        (
            "an end a year before its start",
            "2026-03-01T00:00:00Z",
            "2025-03-01T00:00:00Z",
        ),
    ];

    for (case, start, end) in rows {
        let (status, answered) =
            get_finding_metrics(&emulator, REGION, &membership_id, start, end).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {answered:?}"
        );
        assert_eq!(
            answered["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: expected the modelled ValidationException, got {:?}",
            answered["__type"]
        );
        assert_eq!(
            answered["message"].as_str(),
            Some("endDate must be greater than or equal to startDate"),
            "case {case:?}: expected the refusal to state the rule, got {:?}",
            answered["message"]
        );
        assert_eq!(
            answered["fieldList"][0]["name"].as_str(),
            Some("endDate"),
            "case {case:?}: expected the refusal to name the member that broke the rule, got \
             {:?}",
            answered["fieldList"]
        );
        assert_eq!(
            answered["reason"].as_str(),
            Some("FIELD_VALIDATION_FAILED"),
            "case {case:?}: expected a member-validation reason, got {:?}",
            answered["reason"]
        );
    }
}
