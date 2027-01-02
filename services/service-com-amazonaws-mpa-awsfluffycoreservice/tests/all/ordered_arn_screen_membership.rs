// SPDX-License-Identifier: CC0-1.0

//! The MEMBERSHIP of this service's ordered ARN screen: which functions apply it, and what
//! every one of them answers.
//!
//! The rule under test: the module that owns a service's authorization rules states WHERE
//! each of them is decided, and that statement is the WHOLE membership — so every function
//! of this crate that applies the ordered ARN screen (the member's own ARN grammar before
//! the account boundary) is named in it, and every one of them is the SAME order, because
//! each is a wrapper over the one implementation of it. A census that names some of the
//! homes tells a maintainer adding an ARN-addressed operation that the rest are somebody
//! else's rule, and a second implementation of the order is a second chance to get it
//! backwards.
//!
//! WHICH refusal each step states is the member's resource class, not the operation's: a
//! member whose resource's existence this service REPORTS is told its value is malformed
//! (400) and, inside the grammar, that the account it names is not the caller's (403,
//! naming the action and the ARN); a member whose resource's existence this service
//! WITHHOLDS is told neither, so both steps answer the one bare access-denied sentence
//! (403) — `session_arn_account_boundary_order.rs` is that class's own suite.
//!
//! Two halves, so neither can drift from the other:
//!
//! * the membership is read off the crate as it stands — every function whose CODE applies
//!   the order, and every screen the handlers CALL, are collected from `src/` rather than
//!   listed here, so a screen added later cannot escape the census;
//! * the order itself is then driven end to end through ONE operation per wrapper, over a
//!   table whose rows differ along which half of the screen the value breaks (a value
//!   outside the member's grammar that ALSO names another account, the same value in the
//!   caller's own account, a value inside the grammar naming another account, and a value
//!   inside the grammar in the caller's own account) and along the member that carries it
//!   (`ResourceArn`, the member that addresses an approval team, the one addressed by a
//!   session ARN, and the one that addresses an identity source).
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels, the error envelope
//! and the HTTP status are all exercised.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{create_described_team, get_session};
use crate::approval_team_lifecycle::{encode_label, error_code, text, Harness, REGION};
use crate::authorization_gate::expected_denial;
use crate::identity_source_deletion::create_source;

/// The heading `state.rs` states this service's authorization rules under.
const AUTHORIZATION_HEADING: &str = "# Authorization";

/// The call that decides the ACCOUNT BOUNDARY, the second step of the order: a function
/// whose code carries it applies that step itself.
const BOUNDARY_CALL: &str = "authorize_resource_arn(";

/// The call that applies the whole ORDER: a function whose code carries it is a wrapper
/// over the one implementation of it.
const ORDERED_SCREEN_CALL: &str = "screen_addressed_arn(";

/// The account field of every ARN a row asks about that is not the caller's.
const FOREIGN_ACCOUNT: &str = "999999999999";

/// Every `.rs` module under `src/`, as `(path relative to src/, source)`.
fn source_modules() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut modules = Vec::new();
    let mut pending: Vec<PathBuf> = vec![root.clone()];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()))
                .path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let relative = path
                .strip_prefix(&root)
                .expect("every module walked is under src/")
                .to_string_lossy()
                .replace('\\', "/");
            let source = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
            modules.push((relative, source));
        }
    }
    modules.sort();
    modules
}

/// The name a line DEFINES a function under, or `None` when the line is not a definition.
fn defined_function(code: &str) -> Option<&str> {
    let after = code.split_once("fn ").map(|(before, after)| {
        let before = before.trim();
        let is_signature = before.is_empty()
            || before
                .split_whitespace()
                .all(|word| matches!(word, "pub" | "pub(crate)" | "pub(super)" | "async" | "const"));
        (is_signature, after)
    })?;
    if !after.0 {
        return None;
    }
    after.1.split_once('(').map(|(name, _)| name.trim())
}

/// Whether a line is CODE rather than prose: a doc link in a comment names a function, it
/// does not call one.
fn is_code(line: &str) -> bool {
    let code = line.trim_start();
    !code.is_empty() && !code.starts_with("//")
}

/// Every function of this crate that applies a step of the order, as
/// `function -> the module it is written in`. `call` is the step's own call.
///
/// A call is attributed to the function it is written inside — the nearest definition above
/// it — so the rows are the crate's own structure rather than a list this suite keeps.
fn functions_whose_code_calls(call: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for (module, source) in source_modules() {
        let mut current: Option<String> = None;
        for line in source.lines() {
            if !is_code(line) {
                continue;
            }
            if let Some(name) = defined_function(line) {
                current = Some(name.to_string());
                // The definition of the step itself is not an application of it.
                continue;
            }
            if line.contains(call) {
                if let Some(name) = current.clone() {
                    found.insert(name, module.clone());
                }
            }
        }
    }
    found
}

/// The screen names a line of handler CODE calls, in the `screen_<…>` spelling this crate
/// names every screen of the order in.
fn called_screens(code: &str) -> Vec<String> {
    const MARKER: &str = "screen_";
    let mut names = Vec::new();
    let mut rest = code;
    while let Some(at) = rest.find(MARKER) {
        let tail = &rest[at..];
        let name: String = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        // Only a CALL is an application of the screen; a bare mention is not.
        if tail[name.len()..].starts_with('(') {
            names.push(name.clone());
        }
        rest = &tail[name.len().max(MARKER.len())..];
    }
    names
}

/// Every screen of the order a HANDLER of this crate applies, as `screen -> the handler
/// modules that apply it`. These call sites are the ground truth the census has to cover:
/// each is an operation whose authorization decision the module claiming the rule owns.
fn screens_the_handlers_apply() -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (module, source) in source_modules() {
        if !module.starts_with("ops/") {
            continue;
        }
        for line in source.lines() {
            if !is_code(line) {
                continue;
            }
            for name in called_screens(line) {
                found.entry(name).or_default().insert(module.clone());
            }
        }
    }
    found
}

/// The prose of `state.rs`'s authorization section, as it stands on disk: the statement the
/// membership has to be readable from.
fn authorization_census() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/state.rs");
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    let mut section = Vec::new();
    let mut inside = false;
    for line in source.lines() {
        let Some(doc) = line.strip_prefix("//!") else {
            if inside {
                break;
            }
            continue;
        };
        let doc = doc.trim();
        if doc == AUTHORIZATION_HEADING {
            inside = true;
            continue;
        }
        if inside {
            if doc.starts_with("# ") {
                break;
            }
            section.push(doc.to_string());
        }
    }
    assert!(
        !section.is_empty(),
        "state.rs must state this service's authorization rules under \
         {AUTHORIZATION_HEADING:?}"
    );
    section.join(" ")
}

/// The membership is the census: every function of this crate that applies the ordered
/// screen is named where the rule is stated, and the order has ONE implementation, so no
/// two of those functions can decide the two classes in different orders.
#[test]
fn the_authorization_census_names_every_function_that_applies_the_ordered_screen() {
    let census = authorization_census();

    // The second step is decided in exactly one place: every other screen reaches it
    // through that one, which is what makes the order a single rule.
    let deciders = functions_whose_code_calls(BOUNDARY_CALL);
    assert_eq!(
        deciders.len(),
        1,
        "the account boundary must be read in ONE function, so the order cannot be stated \
         twice; it is read in {deciders:?}"
    );
    let (shared, shared_module) = deciders
        .iter()
        .next()
        .expect("the single decider was just counted");
    assert!(
        census.contains(shared.as_str()),
        "the census must name {shared:?} ({shared_module}), the one implementation of the \
         order, got {census:?}"
    );

    // …and every wrapper over it, whichever module it is written in.
    let wrappers = functions_whose_code_calls(ORDERED_SCREEN_CALL);
    let applied = screens_the_handlers_apply();
    let handlers: BTreeSet<&String> = applied.values().flatten().collect();
    assert!(
        handlers.len() >= 10,
        "the rows must span the handlers that apply the order, found {handlers:?} in \
         {applied:?}"
    );
    assert!(
        wrappers.len() >= applied.len(),
        "every screen a handler applies is a wrapper over the one order, found wrappers \
         {wrappers:?} against the screens the handlers apply {applied:?}"
    );
    let modules: BTreeSet<&String> = wrappers.values().collect();
    assert!(
        modules.len() >= 2,
        "the wrappers must be collected from the crate, not from one module, found \
         {wrappers:?}"
    );
    for (screen, modules) in &applied {
        assert!(
            wrappers.contains_key(screen),
            "case {screen:?} (applied in {modules:?}): a screen a handler applies must be a \
             wrapper over the one implementation of the order, which these are: {wrappers:?}"
        );
    }
    for (wrapper, module) in &wrappers {
        assert!(
            census.contains(wrapper.as_str()),
            "case {wrapper:?} ({module}): the census of the authorization rules does not \
             name this home of the ordered screen, so a maintainer reads the handlers that \
             apply it through this function as somebody else's rule; the census is \
             {census:?}"
        );
    }
}

/// The operations one per wrapper, each called through its own route.
#[derive(Clone, Copy, Debug)]
enum Addressed {
    /// `ListTagsForResource`, whose `ResourceArn` is screened by `screen_resource_arn`.
    ListTagsForResource,
    /// `GetApprovalTeam`, whose `Arn` is screened by `screen_approval_team_arn`.
    GetApprovalTeam,
    /// `GetSession`, whose `SessionArn` is screened by `screen_session_arn`.
    GetSession,
    /// `GetIdentitySource`, whose `IdentitySourceArn` is screened by
    /// `screen_identity_source_arn`.
    GetIdentitySource,
}

impl Addressed {
    const ALL: [Self; 4] = [
        Self::ListTagsForResource,
        Self::GetApprovalTeam,
        Self::GetSession,
        Self::GetIdentitySource,
    ];

    /// The operation's name, which an authorization refusal names as the IAM action — on
    /// the classes whose refusal reports it at all.
    fn action(self) -> &'static str {
        match self {
            Self::ListTagsForResource => "ListTagsForResource",
            Self::GetApprovalTeam => "GetApprovalTeam",
            Self::GetSession => "GetSession",
            Self::GetIdentitySource => "GetIdentitySource",
        }
    }

    /// Whether the existence of the resource this member addresses is WITHHELD
    /// (`state::ArnDisclosure::Withheld`), which is what puts the account boundary in front
    /// of the member's grammar and words it with the one bare access-denied sentence.
    fn withholds_existence(self) -> bool {
        matches!(self, Self::GetSession)
    }

    /// The `Message` the ACCOUNT BOUNDARY refuses `value` with on this member's class.
    fn expected_boundary_denial(self, value: &str) -> String {
        if self.withholds_existence() {
            state::ACCESS_DENIED_MESSAGE.to_string()
        } else {
            expected_denial(self.action(), value)
        }
    }

    async fn call(self, harness: &Harness, value: &str) -> (u16, Value) {
        match self {
            Self::ListTagsForResource => {
                harness
                    .call("GET", &format!("/tags/{}", encode_label(value)), None)
                    .await
            }
            Self::GetApprovalTeam => harness.get(value).await,
            Self::GetSession => get_session(harness, value).await,
            Self::GetIdentitySource => {
                harness
                    .call(
                        "GET",
                        &format!("/identity-sources/{}", encode_label(value)),
                        None,
                    )
                    .await
            }
        }
    }

    /// Values OUTSIDE this member's own ARN grammar, each built in `account`, so the two
    /// halves of the screen can be asked at once (`FOREIGN_ACCOUNT`) or the grammar asked
    /// on its own (the caller's own account). Rows differ along which part of the grammar
    /// the value misses.
    fn outside_its_grammar(self, account: &str) -> Vec<(&'static str, String)> {
        match self {
            // `ResourceArn` carries no modelled pattern, so its grammar is that the value
            // is an ARN at all.
            Self::ListTagsForResource => vec![
                ("not an ARN at all", format!("resource-of-{account}")),
                (
                    "five fields, no resource",
                    format!("arn:aws:mpa:{REGION}:{account}"),
                ),
            ],
            // `ApprovalTeamArn`'s resource id is `[a-zA-Z0-9._-]+`, after the
            // `approval-team/` resource kind.
            Self::GetApprovalTeam => vec![
                (
                    "a resource id outside the class the pattern admits",
                    format!("arn:aws:mpa:{REGION}:{account}:approval-team/t!"),
                ),
                (
                    "another resource kind of this service",
                    format!("arn:aws:mpa:{REGION}:{account}:session/t/s-1"),
                ),
            ],
            // `SessionArn`'s resource field carries TWO segments, the team and the session.
            // Both rows still NAME a session, which is all this member's class reports
            // about a value (`session_arn_account_boundary_order.rs`).
            Self::GetSession => vec![
                (
                    "a team segment outside the class the pattern admits",
                    format!("arn:aws:mpa:{REGION}:{account}:session/t!/s-1"),
                ),
                (
                    "a session segment outside the class the pattern admits",
                    format!("arn:aws:mpa:{REGION}:{account}:session/t/s.1"),
                ),
            ],
            // An `IdentitySourceArn` names the `identity-source/` kind of this service.
            Self::GetIdentitySource => vec![
                (
                    "an empty resource id",
                    format!("arn:aws:mpa:{REGION}:{account}:identity-source/"),
                ),
                (
                    "another service's namespace",
                    format!("arn:aws:sso:{REGION}:{account}:identity-source/ids-000000000001"),
                ),
            ],
        }
    }

    /// A value INSIDE this member's grammar naming another account: the second step's own
    /// refusal.
    fn inside_its_grammar(self, account: &str) -> String {
        match self {
            Self::ListTagsForResource | Self::GetApprovalTeam => {
                format!("arn:aws:mpa:{REGION}:{account}:approval-team/probe-team")
            }
            Self::GetSession => {
                format!("arn:aws:mpa:{REGION}:{account}:session/probe-team/session-000000000001")
            }
            Self::GetIdentitySource => {
                format!("arn:aws:mpa:{REGION}:{account}:identity-source/ids-000000000001")
            }
        }
    }
}

/// The ORDER, through every wrapper of the one screen: a value outside the member's grammar
/// earns the GRAMMAR'S refusal even though it also names another account, because the
/// grammar is read first — an ARN the caller cannot be told about is still not an ARN of
/// that member. WHICH refusal each step states is the member's resource class, so for a
/// member whose resource's existence is withheld both steps answer the one access denial.
#[tokio::test]
async fn the_grammar_is_read_before_the_account_boundary_through_every_wrapper() {
    let harness = Harness::new();
    let own = engine::emulator_account_id();

    for addressed in Addressed::ALL {
        let action = addressed.action();

        // Outside the member's grammar AND in another account: the grammar answers, in the
        // refusal its own class states.
        for (case, value) in addressed.outside_its_grammar(FOREIGN_ACCOUNT) {
            let (status, body) = addressed.call(&harness, &value).await;
            let (expected_status, expected_code) = if addressed.withholds_existence() {
                // No malformed value is reported on this class: a value it cannot read
                // names no resource the caller can see, which is what it answers.
                (403, "AccessDeniedException")
            } else {
                (400, "ValidationException")
            };
            assert_eq!(
                status, expected_status,
                "case {case:?} / {action}: expected HTTP {expected_status} for {value:?}, got \
                 {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                expected_code,
                "case {case:?} / {action}: expected {expected_code} for {value:?}, got \
                 {body:?}"
            );
            assert_ne!(
                text(&body, "Message"),
                expected_denial(action, &value),
                "case {case:?} / {action}: the cross-account report answered a value that is \
                 no ARN of this member at all"
            );
        }

        // The same values in the CALLER'S OWN account: the grammar answers them alike, so
        // the step that refused them is the grammar and not the boundary.
        for (case, value) in addressed.outside_its_grammar(own) {
            let (status, body) = addressed.call(&harness, &value).await;
            let expected_status = if addressed.withholds_existence() { 403 } else { 400 };
            assert_eq!(
                status, expected_status,
                "case {case:?} in the caller's own account / {action}: expected HTTP \
                 {expected_status} for {value:?}, got {status} with {body:?}"
            );
        }

        // Inside the grammar, the SAME value in another account is the boundary's own
        // refusal, worded as this service words it for that member's class.
        let foreign = addressed.inside_its_grammar(FOREIGN_ACCOUNT);
        let (status, body) = addressed.call(&harness, &foreign).await;
        assert_eq!(
            status, 403,
            "case the account boundary / {action}: expected HTTP 403 for {foreign:?}, got \
             {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "AccessDeniedException",
            "case the account boundary / {action}: expected the boundary refusal for \
             {foreign:?}, got {body:?}"
        );
        assert_eq!(
            text(&body, "Message"),
            addressed.expected_boundary_denial(&foreign),
            "case the account boundary / {action}: wrong denial wording for {foreign:?}"
        );
    }
}

/// The screen refuses values, not callers: a value inside the member's grammar in the
/// CALLER'S OWN account is past both steps, so each operation answers from the store — the
/// resources this store holds are reported, and the session-addressed read answers the one
/// sentence this service withholds a session's existence with rather than the boundary's.
#[tokio::test]
async fn a_value_inside_the_grammar_in_the_callers_own_account_is_past_the_screen() {
    let harness = Harness::new();
    let own = engine::emulator_account_id();

    let (status, created) =
        create_described_team(&harness, "screen-membership", 1, 1, "screen membership").await;
    assert_eq!(status, 200, "CreateApprovalTeam returned {created:?}");
    let team = text(&created, "Arn");
    let source = create_source(&harness, 1, 0).await;

    // (the operation, the value it is asked for, the answer it is served)
    let served: [(Addressed, String, u16); 3] = [
        (Addressed::ListTagsForResource, team.clone(), 200),
        (Addressed::GetApprovalTeam, team.clone(), 200),
        (Addressed::GetIdentitySource, source.clone(), 200),
    ];
    for (addressed, value, expected) in served {
        let action = addressed.action();
        let (status, body) = addressed.call(&harness, &value).await;
        assert_eq!(
            status, expected,
            "case the caller's own resource / {action}: expected HTTP {expected} for \
             {value:?}, got {status} with {body:?}"
        );
    }

    // Every wrapper, including the session-addressed one: no own-account value inside the
    // member's grammar earns either step's refusal.
    for addressed in Addressed::ALL {
        let action = addressed.action();
        let value = addressed.inside_its_grammar(own);
        let (status, body) = addressed.call(&harness, &value).await;
        assert_ne!(
            status, 400,
            "case the caller's own account / {action}: the grammar refused {value:?}, got \
             {body:?}"
        );
        assert_ne!(
            text(&body, "Message"),
            expected_denial(action, &value),
            "case the caller's own account / {action}: the account boundary refused \
             {value:?} inside the caller's own account, got {body:?}"
        );
        if status == 403 {
            // The one class answered 403 inside the caller's account: a session's
            // existence is not disclosed.
            assert_eq!(
                text(&body, "Message"),
                state::ACCESS_DENIED_MESSAGE,
                "case the caller's own account / {action}: a 403 past the screen must be \
                 the nondisclosure sentence, got {body:?}"
            );
        }
    }
}
