// SPDX-License-Identifier: CC0-1.0

//! Which refusal a `SessionArn` earns in front of its lookup, over the whole grammar of
//! that member and both operations the model addresses by it.
//!
//! The rule under test: an approval session's existence is not disclosed, so a member that
//! addresses one reports only whether the value NAMES A SESSION at all, and nothing about
//! WHICH session a value naming one names.
//!
//! * A value that names no session — one without the `arn` prefix, one in another service's
//!   namespace, one whose resource field is another resource kind or does not split into a
//!   team and a session, or one past the member's declared `@length(max: 2048)` — is refused
//!   `ValidationException` (400) with the one fixed malformed-ARN sentence
//!   (`state::INVALID_ARN_MESSAGE`). That refusal names no session because the value named
//!   none.
//! * A value that does name a session but whose partition, region, account or segment
//!   characters are not the ones the member's `@pattern` declares, a session ARN naming
//!   another account, and a session ARN naming no stored session are all refused
//!   `AccessDeniedException` (403) with the one bare access-denied sentence
//!   (`state::ACCESS_DENIED_MESSAGE`): each of the other answers would tell the caller
//!   something about the session it asked about — where it lives, whose it is, whether it
//!   exists — which is what the refusal exists to withhold.
//!
//! The table is the grammar `SessionArn`'s `@pattern`
//! `^arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:session/[a-zA-Z0-9._-]+/[a-zA-Z0-9_-]+$`
//! declares (`smithy_query(query="shape",shape="SessionArn")`), read field by field: one
//! row per field a value can get wrong, on whichever side of the rule that field falls, plus
//! rows that are no ARN at all and a row past the member's length bound. Each row is built
//! both around the caller's own account id and around accounts that are not the caller's, so
//! the rows differ along which step they break and along the account they name, and each is
//! crossed with both operations the model binds to a `SessionArn`, so the rule is the
//! member's and not one handler's.
//!
//! The contrast test shows what the rule does NOT cover: a member whose resource's
//! existence this service DOES report answers the malformed-value refusal for an ARN outside
//! its own pattern too, so the two classes stay distinguishable.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI label, the error envelope
//! and the HTTP status are all exercised.

use serde_json::Value;
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::get_session;
use crate::approval_team_lifecycle::{error_code, text, Harness, REGION};
use crate::session_cancellation::cancel_session;

/// `SessionArn` is `@length(min: 20, max: 2048)`.
const MAX_SESSION_ARN: usize = 2048;

/// The two operations the model addresses by a `SessionArn` (`smithy_query(query="digest")`:
/// `GetSession` GET `/sessions/{SessionArn}`, `CancelSession` PUT `/sessions/{SessionArn}`).
#[derive(Clone, Copy, Debug)]
enum SessionAddressed {
    GetSession,
    CancelSession,
}

impl SessionAddressed {
    const ALL: [Self; 2] = [Self::GetSession, Self::CancelSession];

    fn action(self) -> &'static str {
        match self {
            Self::GetSession => "GetSession",
            Self::CancelSession => "CancelSession",
        }
    }

    async fn call(self, harness: &Harness, session_arn: &str) -> (u16, Value) {
        match self {
            Self::GetSession => get_session(harness, session_arn).await,
            Self::CancelSession => cancel_session(harness, session_arn).await,
        }
    }
}

/// Account ids to build a row's value around: the caller's own, so the row breaks at most
/// the member's pattern, and three that are not, so it breaks the account boundary too.
fn accounts() -> [&'static str; 4] {
    [
        engine::emulator_account_id(),
        "999999999999",
        "210987654321",
        "123123123123",
    ]
}

/// Which refusal a row earns: the access denial that discloses nothing about the session a
/// value names, or the malformed-value report for a value that names no session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    Denied,
    Malformed,
}

/// A row of the table: how a value is built around the account it names, and which of the
/// two refusals it earns.
struct Cell {
    case: &'static str,
    build: fn(&str) -> String,
    answer: Answer,
}

/// One row per field of `SessionArn`'s pattern a value can get wrong, rows that name no
/// session at all, and rows inside the pattern for the contrast.
fn cells() -> Vec<Cell> {
    vec![
        // Inside the pattern: only the account boundary and the lookup are left, and both
        // answer the denial.
        Cell {
            case: "inside the member's own pattern",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:session/team/session-1"),
            answer: Answer::Denied,
        },
        Cell {
            case: "inside the pattern, in another partition and region",
            build: |account| {
                format!("arn:aws-us-gov:mpa:eu-central-1:{account}:session/Team.A_1-x/s_1-2")
            },
            answer: Answer::Denied,
        },
        // A value that still NAMES a session — the `arn` prefix, this service's namespace
        // and a `session/<team>/<id>` resource — with each field that says WHERE or WHOSE
        // the session is wrong in turn, and the segment characters too: which session the
        // value names is the part this member does not answer.
        Cell {
            case: "a partition outside the class the pattern admits",
            build: |account| format!("arn:amazon:mpa:{REGION}:{account}:session/team/session-1"),
            answer: Answer::Denied,
        },
        Cell {
            case: "an empty partition",
            build: |account| format!("arn::mpa:{REGION}:{account}:session/team/session-1"),
            answer: Answer::Denied,
        },
        Cell {
            case: "a region outside the class the pattern admits",
            build: |account| format!("arn:aws:mpa:US-EAST-1:{account}:session/team/session-1"),
            answer: Answer::Denied,
        },
        Cell {
            case: "an empty region",
            build: |account| format!("arn:aws:mpa::{account}:session/team/session-1"),
            answer: Answer::Denied,
        },
        Cell {
            case: "an account field that is not twelve digits",
            build: |_| format!("arn:aws:mpa:{REGION}:12345:session/team/session-1"),
            answer: Answer::Denied,
        },
        Cell {
            // The session segment is `[a-zA-Z0-9_-]+`: no dot, unlike the team segment.
            case: "a session segment outside the class the pattern admits",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:session/team/session.1"),
            answer: Answer::Denied,
        },
        Cell {
            // The team segment is `[a-zA-Z0-9._-]+`.
            case: "a team segment outside the class the pattern admits",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:session/team!/session-1"),
            answer: Answer::Denied,
        },
        // Naming no session at all: the one thing about its value this member reports.
        Cell {
            case: "another service's namespace",
            build: |account| format!("arn:aws:iam:{REGION}:{account}:session/team/session-1"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "an empty service namespace",
            build: |account| format!("arn:aws::{REGION}:{account}:session/team/session-1"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "the prefix in the wrong case",
            build: |account| format!("ARN:aws:mpa:{REGION}:{account}:session/team/session-1"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "another resource kind of this service",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:approval-team/not-a-session"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "a resource kind no resource of this service carries",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:sessions/team/session-1"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "only the team segment of the resource field",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:session/only-the-team"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "a third segment after the session's own",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:session/team/session-1/more"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "the session resource kind with nothing after it",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:session/"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "an empty resource field",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}:"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "five fields, no resource field",
            build: |account| format!("arn:aws:mpa:{REGION}:{account}"),
            answer: Answer::Malformed,
        },
        Cell {
            case: "the account id where a whole ARN belongs",
            build: |account| format!("a-session-of-account-{account}"),
            answer: Answer::Malformed,
        },
        Cell {
            // `SessionArn` is `@length(min: 20, max: 2048)`: one character past the bound.
            case: "one character past the member's length bound",
            build: |account| {
                let prefix = format!("arn:aws:mpa:{REGION}:{account}:session/team/");
                format!("{prefix}{}", "x".repeat(MAX_SESSION_ARN + 1 - prefix.len()))
            },
            answer: Answer::Malformed,
        },
    ]
}

/// Which refusal each row earns, on both session-addressed operations and whichever account
/// it names: whether the value names a session is reported, and which session it names is
/// withheld behind one and the same access denial.
#[tokio::test]
async fn a_session_arn_is_answered_by_whether_it_names_a_session_and_nothing_further() {
    let harness = Harness::new();

    for cell in cells() {
        for account in accounts() {
            let value = (cell.build)(account);
            for operation in SessionAddressed::ALL {
                let op = operation.action();
                let case = format!("{} / {account} / {op}", cell.case);
                let (status, body) = operation.call(&harness, &value).await;
                let (expected_status, expected_code, expected_message) = match cell.answer {
                    Answer::Denied => (403, "AccessDeniedException", state::ACCESS_DENIED_MESSAGE),
                    Answer::Malformed => (400, "ValidationException", state::INVALID_ARN_MESSAGE),
                };
                assert_eq!(
                    status, expected_status,
                    "case {case:?}: expected HTTP {expected_status} for {value:?}, got \
                     {status} with {body:?}"
                );
                assert_eq!(
                    error_code(&body),
                    expected_code,
                    "case {case:?}: expected {expected_code} for {value:?}, got {body:?}"
                );
                // The WHOLE message, so neither refusal leaks what the other would say:
                // each is fixed text with no part taken from the request.
                assert_eq!(
                    text(&body, "Message"),
                    expected_message,
                    "case {case:?}: expected {expected_message:?} for {value:?}, got {body:?}"
                );
                assert!(
                    !text(&body, "Message").contains(op),
                    "case {case:?}: the refusal must not name the operation, got {body:?}"
                );
                assert!(
                    !text(&body, "Message").contains(value.as_str()),
                    "case {case:?}: the refusal must not quote the value, got {body:?}"
                );
            }
        }
    }
}

/// The table's own classification agrees with the predicate the screen reads, so the rows
/// cannot drift from the rule they are rows of.
#[test]
fn the_tables_rows_are_classified_by_the_predicate_the_screen_reads() {
    for cell in cells() {
        for account in accounts() {
            let value = (cell.build)(account);
            assert_eq!(
                state::addressed_arn::names_a_session(&value),
                cell.answer == Answer::Denied,
                "case {:?} / {account}: expected answer {:?} for {value:?}",
                cell.case,
                cell.answer
            );
        }
    }
}

/// The rule is the session class's, not the whole service's: a member whose resource's
/// existence IS reported — an approval team, read by `GetApprovalTeam` — answers the
/// malformed-value refusal for an ARN outside its own pattern too, including one that does
/// name a resource of this service, so the two classes stay distinguishable by status and
/// code.
#[tokio::test]
async fn a_member_whose_resource_is_reported_also_reports_an_arn_outside_its_pattern() {
    let harness = Harness::new();
    let own = engine::emulator_account_id();

    let malformed = [
        (
            "a team name outside the class the pattern admits",
            format!("arn:aws:mpa:{REGION}:{own}:approval-team/team!"),
        ),
        (
            "a session ARN in the member that addresses a team",
            format!("arn:aws:mpa:{REGION}:{own}:session/team/session-1"),
        ),
        ("no ARN at all", format!("a-team-of-account-{own}")),
    ];

    for (case, value) in malformed {
        let (status, body) = harness.get(&value).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for {value:?}, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException for {value:?}, got {body:?}"
        );
    }
}
