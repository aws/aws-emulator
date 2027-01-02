// SPDX-License-Identifier: CC0-1.0

//! The malformed-ARN class of this service, over every wording it carries AT ONCE.
//!
//! The rule under test: a value outside the ARN grammar of the member that carried it is
//! refused by the operation that takes the member with 400 `ValidationException`, and
//! WHICH sentence that refusal carries is the member's own — this service words the class
//! in THREE, and no two of them are the same text, so the sentence alone tells a client
//! which kind of ARN it got wrong:
//!
//! 1. a member that ADDRESSES AN APPROVAL TEAM earns the standard constraint-violation
//!    report, naming the member and the expression its value had to satisfy
//!    (`state::addressed_arn::malformed_approval_team_arn`);
//! 2. a member that ADDRESSES AN IDENTITY SOURCE earns the sentence that names the member
//!    it rejected ([`state::INVALID_IDENTITY_SOURCE_ARN_MESSAGE`]);
//! 3. every other ARN-valued member earns the one fixed sentence this service words the
//!    rest of the class with ([`state::INVALID_ARN_MESSAGE`]), which names neither.
//!
//! `approval_team_arn_refusal_wording.rs`, `identity_source_arn_addressing.rs` and
//! `rejection_wording.rs` pin each of those wordings on the members that earn it. What
//! this suite asserts is the CENSUS of the class across the whole service: that it carries
//! exactly these three wordings, that every member answers the one its own class declares
//! and never another's, and that each statement this crate makes about the class FOR THE
//! WHOLE SERVICE names every wording in it — so a maintainer adding an ARN-valued member
//! reads the mapping the service implements rather than a count the code contradicts.
//!
//! The rows cross members of all three classes with values outside each member's own
//! grammar, varied along which field of `arn:<partition>:<service>:<region>:<account>:
//! <resource>` is missing, empty or mis-cased and along the resource kind the value names.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{encode_label, error_code, text, Harness, REGION};

/// What AWS's constraint report opens with when ONE violation is reported.
const REPORT_ENVELOPE: &str = "1 validation error detected: ";

/// `ApprovalTeamArn`'s `@pattern` as a report STATES it — the expression the model
/// declares (`smithy_query(query="shape",shape="ApprovalTeamArn")`) without the `^` / `$`
/// pair Smithy wraps a whole-value match in.
const REPORTED_TEAM_PATTERN: &str =
    "arn:aws(-[^:]+)?:mpa:[a-z0-9-]{1,20}:[0-9]{12}:approval-team/[a-zA-Z0-9._-]+";

/// The constructor each wording of this class is built by, as this crate's prose names it.
/// The census asserts there are as many wordings on the wire as there are entries here.
const WORDING_CONSTRUCTORS: [&str; 3] = [
    "malformed_approval_team_arn",
    "invalid_identity_source_arn",
    "invalid_arn",
];

/// Which wording of the class a member earns, and the name this suite reports it under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Wording {
    /// The constraint-violation report, naming the member — as a constraint clause spells
    /// it, lowerCamel — and the expression the value had to satisfy.
    ConstraintReport(&'static str),
    /// The sentence that names the member it rejected.
    IdentitySource,
    /// The one fixed sentence the rest of the class is worded with.
    Fixed,
}

impl Wording {
    /// The class this wording belongs to, so reports for different member names still
    /// count as ONE wording of the class.
    fn class(self) -> &'static str {
        match self {
            Self::ConstraintReport(_) => "the per-member constraint report",
            Self::IdentitySource => "the sentence naming the identity-source member",
            Self::Fixed => "the one fixed sentence",
        }
    }

    /// The `Message` a refusal of this wording carries for `value`.
    fn expected_message(self, value: &str) -> String {
        match self {
            Self::ConstraintReport(member_path) => format!(
                "{REPORT_ENVELOPE}Value '{value}' at '{member_path}' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 {REPORTED_TEAM_PATTERN}"
            ),
            Self::IdentitySource => state::INVALID_IDENTITY_SOURCE_ARN_MESSAGE.to_string(),
            Self::Fixed => state::INVALID_ARN_MESSAGE.to_string(),
        }
    }
}

/// One ARN-valued member of this service, named by the operation that takes it. Every
/// member an operation of this service is ADDRESSED BY is represented, across all three
/// classes: all six that address an approval team (both member names the model uses for
/// it, over the reads and the writes alike), both that address an identity source, and
/// five of the rest, spanning both members that address a session, both policy references
/// and a `ResourceArn` — so the census covers each member the model gives an ARN
/// `@pattern` as well as the members whose grammar this service declares itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Member {
    GetApprovalTeam,
    UpdateApprovalTeam,
    StartActiveApprovalTeamDeletion,
    DeleteInactiveApprovalTeamVersion,
    StartApprovalTeamBaseline,
    ListSessions,
    GetIdentitySource,
    DeleteIdentitySource,
    GetSession,
    CancelSession,
    GetPolicyVersion,
    ListPolicyVersions,
    ListTagsForResource,
}

impl Member {
    const ALL: [Self; 13] = [
        Self::GetApprovalTeam,
        Self::UpdateApprovalTeam,
        Self::StartActiveApprovalTeamDeletion,
        Self::DeleteInactiveApprovalTeamVersion,
        Self::StartApprovalTeamBaseline,
        Self::ListSessions,
        Self::GetIdentitySource,
        Self::DeleteIdentitySource,
        Self::GetSession,
        Self::CancelSession,
        Self::GetPolicyVersion,
        Self::ListPolicyVersions,
        Self::ListTagsForResource,
    ];

    /// The wording this member's class earns. Five operations spell the team-addressing
    /// member `Arn` and `ListSessions` spells it `ApprovalTeamArn`, which a constraint
    /// clause states in lowerCamel.
    fn wording(self) -> Wording {
        match self {
            Self::GetApprovalTeam
            | Self::UpdateApprovalTeam
            | Self::StartActiveApprovalTeamDeletion
            | Self::DeleteInactiveApprovalTeamVersion
            | Self::StartApprovalTeamBaseline => Wording::ConstraintReport("arn"),
            Self::ListSessions => Wording::ConstraintReport("approvalTeamArn"),
            Self::GetIdentitySource | Self::DeleteIdentitySource => Wording::IdentitySource,
            Self::GetSession
            | Self::CancelSession
            | Self::GetPolicyVersion
            | Self::ListPolicyVersions
            | Self::ListTagsForResource => Wording::Fixed,
        }
    }

    /// Call the operation with `value` in the member, and nothing else wrong with the
    /// request.
    async fn call(self, harness: &Harness, value: &str) -> (u16, Value) {
        let label = encode_label(value);
        match self {
            Self::GetApprovalTeam => {
                harness
                    .call("GET", &format!("/approval-teams/{label}"), None)
                    .await
            }
            Self::UpdateApprovalTeam => {
                harness
                    .call(
                        "PATCH",
                        &format!("/approval-teams/{label}"),
                        Some(json!({ "Description": "a new description" })),
                    )
                    .await
            }
            Self::StartActiveApprovalTeamDeletion => {
                harness
                    .call("POST", &format!("/approval-teams/{label}?Delete"), None)
                    .await
            }
            Self::DeleteInactiveApprovalTeamVersion => {
                harness
                    .call("DELETE", &format!("/approval-teams/{label}/1"), None)
                    .await
            }
            Self::StartApprovalTeamBaseline => {
                harness
                    .call(
                        "POST",
                        &format!("/approval-teams/{label}/baseline"),
                        Some(json!({})),
                    )
                    .await
            }
            Self::ListSessions => {
                harness
                    .call(
                        "POST",
                        &format!("/approval-teams/{label}/sessions/?List"),
                        Some(json!({})),
                    )
                    .await
            }
            Self::GetIdentitySource => {
                harness
                    .call("GET", &format!("/identity-sources/{label}"), None)
                    .await
            }
            Self::DeleteIdentitySource => {
                harness
                    .call("DELETE", &format!("/identity-sources/{label}"), None)
                    .await
            }
            Self::GetSession => harness.call("GET", &format!("/sessions/{label}"), None).await,
            Self::CancelSession => harness.call("PUT", &format!("/sessions/{label}"), None).await,
            Self::GetPolicyVersion => {
                harness
                    .call("GET", &format!("/policy-versions/{label}"), None)
                    .await
            }
            Self::ListPolicyVersions => {
                harness
                    .call("POST", &format!("/policies/{label}/?List"), None)
                    .await
            }
            Self::ListTagsForResource => harness.call("GET", &format!("/tags/{label}"), None).await,
        }
    }

    /// Well-formed ARNs of a kind this member does NOT address, which are outside its own
    /// grammar and inside the caller's account, so the grammar is what refuses them.
    ///
    /// `ResourceArn` has no row: the model declares no pattern for it (`String`,
    /// `@length(max: 1000)`), so what counts as its grammar is that the value is an ARN at
    /// all, and a well-formed ARN of another kind resolves to nothing instead of being
    /// refused (`rejection_wording.rs` pins that answer).
    fn well_formed_arns_of_another_kind(self) -> Vec<(&'static str, String)> {
        let own = engine::emulator_account_id();
        let team = format!("arn:aws:mpa:{REGION}:{own}:approval-team/some-team");
        let identity_source = format!("arn:aws:mpa:{REGION}:{own}:identity-source/ids-000000000001");
        let session = format!("arn:aws:mpa:{REGION}:{own}:session/some-team/session-000000000001");
        // `UnqualifiedPolicyArn` names a policy; `QualifiedPolicyArn` adds `/<version>`.
        let policy = "arn:aws:mpa:::aws:policy/IdentityCenter/MPAApprovalTeamPolicy".to_string();
        let policy_version = format!("{policy}/$DEFAULT");
        match self {
            Self::GetApprovalTeam
            | Self::UpdateApprovalTeam
            | Self::StartActiveApprovalTeamDeletion
            | Self::DeleteInactiveApprovalTeamVersion
            | Self::StartApprovalTeamBaseline
            | Self::ListSessions => vec![
                ("an identity source's ARN", identity_source),
                ("an approval session's ARN", session),
            ],
            Self::GetIdentitySource | Self::DeleteIdentitySource => vec![
                ("an approval team's ARN", team),
                ("an approval session's ARN", session),
            ],
            Self::GetSession | Self::CancelSession => vec![
                ("an approval team's ARN", team),
                ("an identity source's ARN", identity_source),
                (
                    "a session ARN carrying only the team segment",
                    format!("arn:aws:mpa:{REGION}:{own}:session/some-team"),
                ),
            ],
            Self::GetPolicyVersion => vec![
                ("an approval team's ARN", team),
                ("a policy ARN with no version segment", policy),
            ],
            Self::ListPolicyVersions => vec![
                ("an approval team's ARN", team),
                ("a policy reference naming one version", policy_version),
            ],
            Self::ListTagsForResource => Vec::new(),
        }
    }

    /// Whether this member's class WITHHOLDS the existence of the resource it addresses
    /// (`state::ArnDisclosure::Withheld`, which of this service's members is so is stated in
    /// `src/state.rs`): such a member reports only whether the value NAMES the resource at
    /// all, so a value that does name one earns the access denial rather than any wording of
    /// this census. `session_arn_account_boundary_order.rs` pins that answer.
    fn withholds_existence(self) -> bool {
        matches!(self, Self::GetSession | Self::CancelSession)
    }

    /// Every value this suite sends the member: the values that are no ARN at all, plus
    /// the well-formed ARNs of another kind that are outside this member's own grammar —
    /// minus, for a member that reports only whether the value names its resource, the
    /// values that do name one ([`Self::withholds_existence`]).
    fn values_outside_its_grammar(self) -> Vec<(&'static str, String)> {
        let mut values = values_that_are_not_arns();
        values.extend(self.well_formed_arns_of_another_kind());
        if self.withholds_existence() {
            values.retain(|(_, value)| !state::addressed_arn::names_a_session(value));
        }
        values
    }
}

/// Values that are no Amazon Resource Name at all, so they are outside EVERY ARN-valued
/// member's grammar whichever class the member falls in. Rows differ along which field of
/// `arn:<partition>:<service>:<region>:<account>:<resource>` is missing, empty or
/// mis-cased.
fn values_that_are_not_arns() -> Vec<(&'static str, String)> {
    let own = engine::emulator_account_id();
    vec![
        ("not an ARN at all", "not-an-arn-at-all".to_string()),
        ("the prefix alone", "arn".to_string()),
        (
            "five fields, no resource field",
            format!("arn:aws:mpa:{REGION}:{own}"),
        ),
        (
            "an empty resource field",
            format!("arn:aws:mpa:{REGION}:{own}:"),
        ),
        (
            "an empty partition",
            format!("arn::mpa:{REGION}:{own}:approval-team/some-team"),
        ),
        (
            "the prefix in the wrong case",
            format!("ARN:aws:mpa:{REGION}:{own}:approval-team/some-team"),
        ),
    ]
}

/// Every member answers the malformed-ARN refusal of ITS OWN class — the same status and
/// error code throughout, and the sentence its class declares — and the class carries as
/// many distinct wordings as this service has constructors for it, no two of which are the
/// same text.
#[tokio::test]
async fn every_member_earns_the_wording_of_its_own_class_and_no_other() {
    let harness = Harness::new();

    // Every `Message` seen, grouped by the class of the member that answered it: the
    // census the three wordings have to come out of pairwise distinct.
    let mut answers: BTreeMap<&'static str, BTreeSet<String>> = BTreeMap::new();

    for member in Member::ALL {
        let wording = member.wording();
        for (row, value) in member.values_outside_its_grammar() {
            let case = format!("{member:?} / {row}");
            let (status, body) = member.call(&harness, &value).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected error code ValidationException, got {body:?}"
            );
            let message = text(&body, "Message");
            assert_eq!(
                message,
                wording.expected_message(&value),
                "case {case:?}: expected {}, got {body:?}",
                wording.class()
            );
            // `ValidationException` declares exactly one member, `Message`, with no
            // `jsonName`: a refusal spelled any other way leaves it unset.
            assert!(
                body.get("message").is_none(),
                "case {case:?}: the refusal carries a message member the model does not \
                 declare, so the modelled one is absent: {body:?}"
            );
            answers.entry(wording.class()).or_default().insert(message);
        }
    }

    assert_eq!(
        answers.len(),
        WORDING_CONSTRUCTORS.len(),
        "the class was answered in {} wording(s) over the members called, and this service \
         builds {}: {answers:?}",
        answers.len(),
        WORDING_CONSTRUCTORS.len()
    );

    // The two fixed sentences are one sentence each, whichever member of their class
    // answered and whatever value it was given.
    for (class, expected) in [
        (
            Wording::Fixed.class(),
            state::INVALID_ARN_MESSAGE.to_string(),
        ),
        (
            Wording::IdentitySource.class(),
            state::INVALID_IDENTITY_SOURCE_ARN_MESSAGE.to_string(),
        ),
    ] {
        let seen = answers.get(class).unwrap_or_else(|| {
            panic!("case {class:?}: no member of this class was called: {answers:?}")
        });
        assert_eq!(
            seen,
            &BTreeSet::from([expected]),
            "case {class:?}: the sentence varied with the member or the value: {seen:?}"
        );
    }

    // And no wording of the class is stated for another class's member: the three answers
    // share no text, which is what lets a client tell them apart.
    let classes: Vec<&&str> = answers.keys().collect();
    for (index, left) in classes.iter().enumerate() {
        for right in classes.iter().skip(index + 1) {
            let shared: Vec<&String> = answers[**left].intersection(&answers[**right]).collect();
            assert!(
                shared.is_empty(),
                "case {left:?} vs {right:?}: the two classes answer the same text {shared:?}"
            );
        }
    }
}

/// Where this crate states the malformed-ARN class FOR THE WHOLE SERVICE, it names every
/// wording the class carries.
///
/// These four are the service-wide statements: the crate README's ARN section, the refusal
/// census in `src/state.rs`, the grammar module's header and the refusal-override seam in
/// `src/service.rs`, each of which tells a maintainer how the whole class is worded. A
/// per-operation header states only the wordings its own members earn, so it is not one of
/// them. A statement that names fewer wordings than the service answers (the census above
/// counts them) sends a maintainer adding an ARN-valued member to the wrong constructor.
#[test]
fn every_service_wide_statement_of_the_class_names_every_wording_it_carries() {
    // (the file, the line prefix its PROSE is written with) — the names have to be in the
    // statement itself, not in the code the file also holds, so each row reads only the lines
    // the statement is written on: the whole of a markdown file, the module header of a
    // module that states the class for the service, and the comments of the seam that does.
    const SERVICE_WIDE_STATEMENTS: [(&str, &str); 4] = [
        ("README.md", ""),
        ("src/state.rs", "//!"),
        ("src/state/addressed_arn.rs", "//!"),
        ("src/service.rs", "//"),
    ];

    for (relative, prose) in SERVICE_WIDE_STATEMENTS {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
        // A constant is spelled in upper case and its constructor in lower; the statement
        // may name either.
        let statement: String = source
            .lines()
            .filter(|line| line.trim_start().starts_with(prose))
            .map(|line| line.to_ascii_lowercase())
            .collect::<Vec<String>>()
            .join("\n");
        for constructor in WORDING_CONSTRUCTORS {
            assert!(
                statement.contains(constructor),
                "case {relative:?}: the service-wide statement of the malformed-ARN class \
                 does not name the wording {constructor:?}, so a maintainer reading it \
                 words a new member with another class's sentence"
            );
        }
    }
}
