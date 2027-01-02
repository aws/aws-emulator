// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two refusals a member that ADDRESSES AN APPROVAL TEAM earns,
//! and for how each is worded.
//!
//! Two rules are under test, each over a TABLE whose rows span the class it generalises
//! over rather than one request:
//!
//! 1. **A value outside the member's `@pattern` is reported as a constraint violation.**
//!    The six members that address an approval team all target `ApprovalTeamArn`
//!    (`@length(20..2048)`, `@pattern` below), and a value outside that expression is
//!    refused 400 `ValidationException` with the standard report naming the member and the
//!    expression: `1 validation error detected: Value '<value>' at '<member>' failed to
//!    satisfy constraint: Member must satisfy regular expression pattern: <pattern>`, the
//!    pattern reported without the whole-value anchors Smithy wraps it in. The rows cross
//!    every one of those six members with values outside the expression, varied along
//!    which field of the ARN is wrong (prefix, partition, namespace, region, account,
//!    resource kind, resource id), the resource kind named, the account named and the
//!    length — so the report is asserted for both member names the model uses (`arn` and
//!    `approvalTeamArn`) and for a value of any form.
//!
//! 2. **An operation whose work REQUIRES the team words its 404 for a required
//!    resource.** `StartApprovalTeamBaseline` mints a session FOR the team its `Arn`
//!    names rather than reporting that team, so an ARN inside the caller's account that
//!    no stored team carries is refused 404 `ResourceNotFoundException` with
//!    [`state::REQUIRED_RESOURCE_NOT_FOUND_MESSAGE`], whatever `ApproverIds` carries,
//!    while the ARN-addressed reads of the very same ARN answer
//!    [`state::RESOURCE_NOT_FOUND_MESSAGE`]. The rows vary the unknown ARN and the
//!    `ApproverIds` member from absent to the modelled maximum.
//!
//! The two classes have to stay distinguishable by their TEXT, which is what the controls
//! pin: a well-formed own-account team ARN naming no team is never the grammar report, and
//! a malformed value on a member that addresses something else (a session, a policy, a
//! `ResourceArn`) is still the one fixed sentence this service words that class with
//! ([`state::INVALID_ARN_MESSAGE`]).
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts.

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{create_described_team, start_baseline, stored_approver_ids};
use crate::approval_team_lifecycle::{
    encode_label, error_code, expected_arn, text, Harness, REGION,
};
use crate::identity_source_in_use_by_pending_update::wait_until_team_is_active;

/// `ApprovalTeamArn`'s `@pattern` as a refusal REPORTS it: the expression the model
/// declares (`smithy_query(query="shape",shape="ApprovalTeamArn")`,
/// `^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+$`)
/// without the `^` / `$` pair Smithy wraps a whole-value match in.
const REPORTED_PATTERN: &str =
    "arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+";

/// `ApprovalTeamArn` is `@length(min: 20, max: 2048)`, counted in characters.
const MAX_TEAM_ARN: usize = 2048;

/// `StartApprovalTeamBaselineApproverIds` is `@length(max: 20)`.
const MAX_APPROVER_IDS: usize = 20;

/// Longest `Message` any error of this service may carry, from the `@length(max: 1000)`
/// every `Message` member declares.
const MAX_MESSAGE: usize = 1000;

/// The report AWS answers a value outside its member's `@pattern` with, spelled here from
/// the template rather than taken from the code under test.
///
/// `member_path` is the member's wire name as a constraint clause states it (lowerCamel),
/// and `value` the rejected value exactly as the request carried it; everything else is
/// fixed text.
pub(crate) fn expected_report(member_path: &str, value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member_path}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {REPORTED_PATTERN}"
    )
}

/// Every member of this service that ADDRESSES an approval team: the operation that takes
/// it, and the member's wire name as a constraint clause states it.
///
/// Five operations declare the member `Arn` and `ListSessions` declares it
/// `ApprovalTeamArn`, all six targeting `ApprovalTeamArn`
/// (`smithy_query(query="operation",operation="GetApprovalTeam,UpdateApprovalTeam,\
/// StartActiveApprovalTeamDeletion,DeleteInactiveApprovalTeamVersion,ListSessions,\
/// StartApprovalTeamBaseline")`).
const TEAM_ADDRESSED: [(&str, &str); 6] = [
    ("GetApprovalTeam", "arn"),
    ("UpdateApprovalTeam", "arn"),
    ("StartActiveApprovalTeamDeletion", "arn"),
    ("DeleteInactiveApprovalTeamVersion", "arn"),
    ("StartApprovalTeamBaseline", "arn"),
    ("ListSessions", "approvalTeamArn"),
];

/// Call the operation named by `operation` with `arn` in the member that addresses the
/// team, and nothing else wrong with the request.
async fn call_addressing_team(harness: &Harness, operation: &str, arn: &str) -> (u16, Value) {
    let label = encode_label(arn);
    match operation {
        "GetApprovalTeam" => harness.call("GET", &format!("/approval-teams/{label}"), None).await,
        "UpdateApprovalTeam" => {
            harness
                .call(
                    "PATCH",
                    &format!("/approval-teams/{label}"),
                    Some(json!({ "Description": "a new description" })),
                )
                .await
        }
        "StartActiveApprovalTeamDeletion" => {
            harness
                .call("POST", &format!("/approval-teams/{label}?Delete"), None)
                .await
        }
        "DeleteInactiveApprovalTeamVersion" => {
            harness
                .call("DELETE", &format!("/approval-teams/{label}/1"), None)
                .await
        }
        "StartApprovalTeamBaseline" => {
            harness
                .call(
                    "POST",
                    &format!("/approval-teams/{label}/baseline"),
                    Some(json!({})),
                )
                .await
        }
        "ListSessions" => {
            harness
                .call(
                    "POST",
                    &format!("/approval-teams/{label}/sessions/?List"),
                    Some(json!({})),
                )
                .await
        }
        other => panic!("{other} does not address an approval team"),
    }
}

/// Values outside `ApprovalTeamArn`'s `@pattern`, each short enough to be quoted back
/// whole. Rows differ along WHICH field of the ARN is outside the expression — the `arn`
/// prefix, the partition, the service namespace, the region, the account, the resource
/// kind, the resource id — along the resource kind named, and along the account named, so
/// the grammar class is shown to be decided before the account boundary.
fn values_outside_the_pattern() -> Vec<(&'static str, String)> {
    let own = engine::emulator_account_id();
    vec![
        ("not an ARN at all", "not-an-arn-at-all".to_string()),
        ("the prefix alone", "arn".to_string()),
        (
            "a well-formed session ARN, the wrong resource kind for this member",
            format!("arn:aws:mpa:{REGION}:{own}:session/some-team/session-000000000001"),
        ),
        (
            "an identity-source ARN",
            format!("arn:aws:mpa:{REGION}:{own}:identity-source/ids-000000000001"),
        ),
        (
            "a policy reference",
            "arn:aws:mpa:::aws:policy/IdentityCenter/MPAApprovalTeamPolicy/$DEFAULT".to_string(),
        ),
        (
            "another service's namespace",
            format!("arn:aws:iam:{REGION}:{own}:approval-team/some-team"),
        ),
        (
            "a team name carrying one character outside [a-zA-Z0-9._-]",
            format!("arn:aws:mpa:{REGION}:{own}:approval-team/some-team!"),
        ),
        (
            "an empty team name",
            format!("arn:aws:mpa:{REGION}:{own}:approval-team/"),
        ),
        (
            "an upper-case region",
            format!("arn:aws:mpa:US-EAST-1:{own}:approval-team/some-team"),
        ),
        (
            "a region of 21 characters, one past the region class",
            format!("arn:aws:mpa:{}:{own}:approval-team/some-team", "r".repeat(21)),
        ),
        (
            "an account field of eleven digits",
            format!("arn:aws:mpa:{REGION}:00000000000:approval-team/some-team"),
        ),
        (
            "an account field that is not digits",
            format!("arn:aws:mpa:{REGION}:00000000000a:approval-team/some-team"),
        ),
        (
            "an empty partition",
            format!("arn::mpa:{REGION}:{own}:approval-team/some-team"),
        ),
        (
            "a partition outside the aws family",
            format!("arn:azure:mpa:{REGION}:{own}:approval-team/some-team"),
        ),
        (
            "the prefix in the wrong case",
            format!("ARN:aws:mpa:{REGION}:{own}:approval-team/some-team"),
        ),
        (
            // The grammar is read before the account boundary, so a value that is
            // malformed AND names another account earns the 400, never the 403.
            "a malformed ARN in another account",
            "arn:aws:mpa:us-east-1:999999999999:approval-team/team!".to_string(),
        ),
    ]
}

/// Rule 1: every member that addresses an approval team reports a value outside
/// `ApprovalTeamArn`'s `@pattern` as a constraint violation, naming that member and the
/// expression — on `ValidationException`'s own `@required` `Message` member.
#[tokio::test]
async fn a_value_outside_the_team_arn_pattern_is_reported_as_a_constraint_violation() {
    let harness = Harness::new();

    for (operation, member_path) in TEAM_ADDRESSED {
        for (row, value) in values_outside_the_pattern() {
            let case = format!("{operation} / {row}");
            let (status, body) = call_addressing_team(&harness, operation, &value).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: wrong error code in {body:?}"
            );
            assert_eq!(
                text(&body, "Message"),
                expected_report(member_path, &value),
                "case {case:?}: wrong refusal wording in {body:?}"
            );
            // `ValidationException` declares exactly one member, `Message`, with no
            // `jsonName`: a refusal spelled any other way leaves it unset.
            assert!(
                body.get("message").is_none(),
                "case {case:?}: the refusal carries a message member the model does not \
                 declare, so the modelled one is absent: {body:?}"
            );
        }
    }
}

/// Rule 1 for a value too long to quote whole: the report is held to the bound its own
/// member declares and still names the member and the expression, which is what the report
/// exists to state.
#[tokio::test]
async fn a_report_for_an_over_long_value_still_names_the_member_and_the_pattern() {
    let harness = Harness::new();
    // One character past `ApprovalTeamArn`'s maximum, so the value is outside the member's
    // grammar and far longer than the `Message` that has to carry it.
    let prefix = format!(
        "arn:aws:mpa:{REGION}:{}:approval-team/",
        engine::emulator_account_id()
    );
    let value = format!(
        "{prefix}{}",
        "n".repeat(MAX_TEAM_ARN + 1 - prefix.chars().count())
    );
    assert_eq!(
        value.chars().count(),
        MAX_TEAM_ARN + 1,
        "the row was built {} characters long",
        value.chars().count()
    );

    for (operation, member_path) in TEAM_ADDRESSED {
        let (status, body) = call_addressing_team(&harness, operation, &value).await;
        let message = text(&body, "Message");
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {operation}: expected the grammar refusal, got {status} with {body:?}"
        );
        assert!(
            message.len() <= MAX_MESSAGE,
            "case {operation}: the refusal is {} bytes, past the bound Message declares: \
             {message:?}",
            message.len()
        );
        assert!(
            message.starts_with(&format!("1 validation error detected: Value '{prefix}")),
            "case {operation}: the report does not open by quoting the value: {message:?}"
        );
        assert!(
            message.ends_with(&format!(
                "at '{member_path}' failed to satisfy constraint: Member must satisfy regular \
                 expression pattern: {REPORTED_PATTERN}"
            )),
            "case {operation}: the report lost the member or the pattern: {message:?}"
        );
        // What was cut is reported as the byte count of what was sent, so a caller still
        // reads how much it submitted.
        assert!(
            message.contains(&format!("[{} bytes]", value.len())),
            "case {operation}: the report does not state the submitted size: {message:?}"
        );
    }
}

/// The grammar class stays distinguishable by its TEXT from the two answers a value INSIDE
/// the member's grammar earns — the account boundary and the existence answer — so a
/// client can tell "that is not a team ARN" from "that team does not exist".
#[tokio::test]
async fn a_well_formed_own_account_team_arn_is_never_the_grammar_report() {
    let harness = Harness::new();
    let unknown = expected_arn("never-created-team");

    // The delete is `@idempotent`: a version that is already gone leaves the caller in the
    // state it asked for, so a well-formed ARN naming no team is a success.
    let (status, body) =
        call_addressing_team(&harness, "DeleteInactiveApprovalTeamVersion", &unknown).await;
    assert_eq!(
        status, 200,
        "a well-formed ARN naming no team must still be a successful delete, got {status} \
         with {body:?}"
    );

    // The reads report the team's existence, with the sentence this service words an
    // addressed lookup that resolves to nothing with.
    for operation in ["GetApprovalTeam", "ListSessions"] {
        let (status, body) = call_addressing_team(&harness, operation, &unknown).await;
        assert_eq!(
            (status, error_code(&body).as_str(), text(&body, "Message").as_str()),
            (
                404,
                "ResourceNotFoundException",
                state::RESOURCE_NOT_FOUND_MESSAGE
            ),
            "case {operation}: expected the addressed-lookup not-found, got {status} with \
             {body:?}"
        );
    }

    // And the write that REQUIRES the team words the same absence for a required resource.
    let (status, body) =
        call_addressing_team(&harness, "StartApprovalTeamBaseline", &unknown).await;
    assert_eq!(
        (status, error_code(&body).as_str(), text(&body, "Message").as_str()),
        (
            404,
            "ResourceNotFoundException",
            state::REQUIRED_RESOURCE_NOT_FOUND_MESSAGE
        ),
        "the baseline's 404 is not worded for a required resource: {status} with {body:?}"
    );
}

/// A malformed value on a member that addresses something OTHER than an approval team is
/// still the one fixed sentence this service words that class with: the per-member report
/// is the approval-team class and is not stated for the rest.
///
/// The members that address a SESSION are the one class that reports only whether the value
/// NAMES a session — a session's existence is not disclosed, so a value that does name one
/// earns the access denial whatever else is wrong with it
/// (`session_arn_account_boundary_order.rs`) — so they are asserted here for the contrast
/// rather than among the rows.
#[tokio::test]
async fn a_malformed_value_on_another_member_keeps_the_one_fixed_sentence() {
    let harness = Harness::new();
    let own = engine::emulator_account_id();
    // (case, method, uri) — one request per member that carries an ARN of another kind.
    let malformed_session = format!("arn:aws:mpa:{REGION}:{own}:session/team!/session-1");
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "GetPolicyVersion$PolicyVersionArn",
            "GET",
            format!("/policy-versions/{}", encode_label("not-an-arn-at-all")),
        ),
        (
            "ListPolicyVersions$PolicyArn",
            "POST",
            format!("/policies/{}/?List", encode_label("not-an-arn-at-all")),
        ),
        (
            "ListTagsForResource$ResourceArn",
            "GET",
            format!("/tags/{}", encode_label("not-an-arn-at-all")),
        ),
    ];

    for (case, method, uri) in rows {
        let (status, body) = harness.call(method, &uri, None).await;
        assert_eq!(
            (status, error_code(&body).as_str(), text(&body, "Message").as_str()),
            (400, "ValidationException", state::INVALID_ARN_MESSAGE),
            "case {case:?}: expected the one fixed malformed-ARN sentence, got {status} with \
             {body:?}"
        );
    }

    // Neither the per-member report nor the fixed sentence is stated on the session-addressed
    // members: they answer the access denial their resource's non-disclosure words
    // everything with.
    for (case, method) in [
        ("GetSession$SessionArn", "GET"),
        ("CancelSession$SessionArn", "PUT"),
    ] {
        let uri = format!("/sessions/{}", encode_label(&malformed_session));
        let (status, body) = harness.call(method, &uri, None).await;
        assert_eq!(
            (status, error_code(&body).as_str(), text(&body, "Message").as_str()),
            (403, "AccessDeniedException", state::ACCESS_DENIED_MESSAGE),
            "case {case:?}: expected the access denial, got {status} with {body:?}"
        );
    }
}

/// Rule 2: the baseline's 404 for a team this store does not hold is worded for a resource
/// the request REQUIRES, whatever `ApproverIds` carries, and nothing is recorded.
#[tokio::test]
async fn a_baseline_for_a_team_nothing_is_stored_under_names_a_required_resource() {
    let harness = Harness::new();

    // Rows vary the unknown ARN along the team name's form and length and the region, and
    // `ApproverIds` from absent to the modelled maximum.
    let unknown: Vec<(&str, String)> = vec![
        ("a team name nothing was created under", expected_arn("never-created")),
        ("the shortest team name", expected_arn("a")),
        (
            "a team name carrying every character class its pattern admits",
            expected_arn("Team.Alpha_1-9"),
        ),
        (
            "another region of the caller's own account",
            format!(
                "arn:aws:mpa:eu-west-1:{}:approval-team/never-created",
                engine::emulator_account_id()
            ),
        ),
    ];
    let selections: Vec<(&str, Option<Vec<String>>)> = vec![
        ("ApproverIds absent", None),
        ("ApproverIds empty", Some(Vec::new())),
        (
            "one approver id",
            Some(vec!["approver-000000000001".to_string()]),
        ),
        (
            "ApproverIds at its modelled maximum",
            Some(
                (1..=MAX_APPROVER_IDS)
                    .map(|n| format!("approver-{n:012}"))
                    .collect(),
            ),
        ),
    ];

    for (team_case, arn) in &unknown {
        for (selection_case, ids) in &selections {
            let case = format!("{team_case} / {selection_case}");
            let (status, body) = start_baseline(&harness, arn, ids.as_deref()).await;
            assert_eq!(
                (status, error_code(&body).as_str(), text(&body, "Message").as_str()),
                (
                    404,
                    "ResourceNotFoundException",
                    state::REQUIRED_RESOURCE_NOT_FOUND_MESSAGE
                ),
                "case {case:?}: wrong refusal for a team nothing is stored under: {status} \
                 with {body:?}"
            );
            // The refusal is a refusal: no session was opened for it.
            assert!(
                stored_sessions(&harness).is_empty(),
                "case {case:?}: the store began holding sessions: {:?}",
                stored_sessions(&harness)
            );
        }

        // The very same ARN read through the ARN-addressed reads keeps the other sentence,
        // which is the distinction this wording exists for.
        for operation in ["GetApprovalTeam", "ListSessions"] {
            let (status, body) = call_addressing_team(&harness, operation, arn).await;
            assert_eq!(
                (status, error_code(&body).as_str(), text(&body, "Message").as_str()),
                (
                    404,
                    "ResourceNotFoundException",
                    state::RESOURCE_NOT_FOUND_MESSAGE
                ),
                "case {team_case} / {operation}: expected the addressed-lookup not-found, got \
                 {status} with {body:?}"
            );
        }
    }

    // The control: the refusal is about the team not being there. A team that IS recorded
    // and ACTIVE is served, so the 404 above is the lookup and not the answer to every
    // baseline.
    let (status, created) =
        create_described_team(&harness, "baseline-required-resource", 2, 1, "control").await;
    assert_eq!(status, 200, "creating the control team returned {created:?}");
    let team_arn = text(&created, "Arn");
    wait_until_team_is_active(&harness, &team_arn).await;
    let ids = stored_approver_ids(&harness, &team_arn);
    let (status, started) = start_baseline(&harness, &team_arn, Some(&ids)).await;
    assert_eq!(
        status, 200,
        "a baseline on the recorded ACTIVE team returned {status} with {started:?}"
    );
    assert!(
        !text(&started, "BaselineSessionArn").is_empty(),
        "the served baseline named no session: {started:?}"
    );
}

/// Every session ARN the store really holds.
fn stored_sessions(harness: &Harness) -> Vec<String> {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    guard.sessions.keys().cloned().collect()
}
