// SPDX-License-Identifier: CC0-1.0

//! The sign-in session duration a READ of an IAM role reports, end to end over the awsQuery
//! wire.
//!
//! RULE: `Role$MaxSigninSessionDuration` reports the maximum sign-in session duration that
//! APPLIES to the role, so every read of a role carries it: the value a call set on the role,
//! and — for a role no call has set one on — the default that applies to such a role, which
//! is the one-hour session a role is given without a setting of its own ("if this setting is
//! not set, the existing session duration behavior applies", `Role$MaxSigninSessionDuration`;
//! "if you do not specify a value for this setting, the default value of one hour is
//! applied", `CreateRole$MaxSessionDuration`) and the floor of the member's own range
//! (`maxSigninSessionDurationType`, range 3600..7776000, `smithy_query(query="shape",
//! shape="maxSigninSessionDurationType")`). Leaving the member out would make it a
//! three-valued answer a caller cannot read: it could not tell a role carrying no setting
//! from one whose setting was withheld.
//!
//! The setting itself is still what the account HOLDS, which is the other half of the rule:
//! `UpdateRole` sets it and `ResetMaxSigninSessionDuration` clears it, and a cleared role
//! reads back at the default rather than keeping the last value a call gave it. The create's
//! own answer restates what the REQUEST set, as it already restates the trust policy document
//! the request carried, so a role created without the setting is answered with no member.
//!
//! The rows differ along what the rule generalises over: whether a create set the duration,
//! which value it set (the floor of the range, a value inside it, the ceiling), whether an
//! update then set, replaced or cleared it, and which read reports the role — `GetRole`,
//! `ListRoles` (whose page carries the same `Role` shape) and `UpdateRoleDescription`, which
//! answers with the role as it then stands.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and the role fixtures are `tests/all/role_lifecycle.rs`'s.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, optional, param};
use crate::user_lifecycle::{call, element, elements, router};

/// A trust policy every row's role is created with: one well-formed document, since what the
/// rows differ along is the sign-in session duration and not the policy.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"dlm.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The sign-in session duration that applies to a role no call has set one on: one hour,
/// which is also `maxSigninSessionDurationType`'s published minimum. Written out here rather
/// than read from the implementation's constant: what this suite pins is the duration AWS
/// reports, so a changed constant has to fail here rather than agree with itself.
const DEFAULT_SIGNIN_SESSION_SECONDS: &str = "3600";

/// The published bounds of `maxSigninSessionDurationType` (range 3600..7776000), which the
/// rows set the member to at each end and inside.
const PUBLISHED_RANGE: (i64, i64) = (3600, 7_776_000);

/// Create a role, reporting the create's own answer.
async fn create_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    signin_seconds: Option<i64>,
) -> String {
    let mut params = vec![
        param("RoleName", name),
        param("AssumeRolePolicyDocument", TRUST_POLICY),
    ];
    if let Some(seconds) = signin_seconds {
        params.push(param("MaxSigninSessionDuration", &seconds.to_string()));
    }
    let (status, body) = call(router, "CreateRole", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole must succeed, got {status}: {body}"
    );
    body
}

/// The `MaxSigninSessionDuration` every read of `name` reports, asserted to be the same value
/// in each of them — the role's own, not the reading call's.
async fn reported_duration(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, read) = call(router, "GetRole", &[("RoleName", name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetRole must succeed, got {status}: {read}"
    );
    let reported = element(&read, "MaxSigninSessionDuration");

    let (status, listed) = call(router, "ListRoles", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListRoles must succeed, got {status}: {listed}"
    );
    // The page carries every role the account holds — the roles AWS keeps provisioned for a
    // service included — and each entry reports its members in document order, so the two
    // scans line up position by position and the row's own entry is found by name.
    let names = elements(&listed, "RoleName");
    let durations = elements(&listed, "MaxSigninSessionDuration");
    assert_eq!(
        names.len(),
        durations.len(),
        "case {case:?}: every listed role must carry the member, got {listed}"
    );
    let listed_duration = names
        .iter()
        .zip(&durations)
        .find_map(|(listed_name, duration)| (listed_name == name).then_some(duration.clone()))
        .unwrap_or_else(|| panic!("case {case:?}: the listing must report {name:?}: {listed}"));
    assert_eq!(
        listed_duration, reported,
        "case {case:?}: a listed role must carry the duration the role's own read reports \
         {reported:?}, got {listed_duration:?}"
    );

    // The same report through the write that answers with the role as it then stands.
    let params = vec![param("RoleName", name), param("Description", "read back")];
    let (status, described) = call(router, "UpdateRoleDescription", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateRoleDescription must succeed, got {status}: {described}"
    );
    let described_duration = element(&described, "MaxSigninSessionDuration");
    assert_eq!(
        described_duration, reported,
        "case {case:?}: the role a write answers with must carry the duration a read reports \
         {reported:?}, got {described_duration:?}"
    );
    reported
}

/// RULE: a read of a role reports the duration that applies to it — the one a call set, and
/// the default for a role no call has set one on.
#[tokio::test]
async fn every_read_of_a_role_reports_the_sign_in_session_duration_that_applies_to_it() {
    // The rows: a role created with no setting at all, and one created at each end of the
    // published range and inside it.
    let rows: [(&str, Option<i64>, String); 4] = [
        (
            "a role created without the setting",
            None,
            DEFAULT_SIGNIN_SESSION_SECONDS.to_string(),
        ),
        (
            "a role created at the published floor",
            Some(PUBLISHED_RANGE.0),
            PUBLISHED_RANGE.0.to_string(),
        ),
        (
            "a role created inside the published range",
            Some(14_400),
            "14400".to_string(),
        ),
        (
            "a role created at the published ceiling",
            Some(PUBLISHED_RANGE.1),
            PUBLISHED_RANGE.1.to_string(),
        ),
    ];

    for (case, set, expected) in rows {
        // One account per row, so no row reads a role another row created.
        let router = router();
        let name = "signin-duration-role";
        create_role(&router, case, name, set).await;
        let reported = reported_duration(&router, case, name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the reported duration {expected:?}, got {reported:?}"
        );
    }
}

/// RULE, continued: the create's own answer restates what the REQUEST set, so a create that
/// named no duration answers with no member while the read of the same role reports the
/// default that applies to it.
#[tokio::test]
async fn a_create_answers_with_the_duration_the_request_set() {
    let router = router();

    let created = create_role(&router, "a create naming no duration", "plain-role", None).await;
    let answered = optional(&created, "MaxSigninSessionDuration");
    assert!(
        answered.is_none(),
        "a create that set no duration must answer with no MaxSigninSessionDuration, got \
         {answered:?}"
    );
    let reported = reported_duration(&router, "a create naming no duration", "plain-role").await;
    assert_eq!(
        reported, DEFAULT_SIGNIN_SESSION_SECONDS,
        "the read of that role must report the duration that applies to it, got {reported:?}"
    );

    let created = create_role(
        &router,
        "a create naming a duration",
        "configured-role",
        Some(7200),
    )
    .await;
    let answered = optional(&created, "MaxSigninSessionDuration");
    assert_eq!(
        answered.as_deref(),
        Some("7200"),
        "a create that set a duration must answer with it, got {answered:?}"
    );
}

/// RULE, continued: an update SETS the role's own duration and a reset CLEARS it, after which
/// the read reports the default that applies to a role carrying none — not the value the
/// cleared setting held.
#[tokio::test]
async fn an_update_sets_the_duration_and_a_reset_returns_the_role_to_the_default() {
    // The rows: every starting point crossed with every value an update sets, so the reset
    // row below is reached from a role that was created with a setting and from one that was
    // given one by the update alone.
    let rows: [(&str, Option<i64>, i64); 4] = [
        ("set on a role created without one", None, 7200),
        ("replaced on a role created with one", Some(3600), 86_400),
        (
            "raised to the published ceiling",
            Some(14_400),
            PUBLISHED_RANGE.1,
        ),
        (
            "lowered to the published floor",
            Some(PUBLISHED_RANGE.1),
            PUBLISHED_RANGE.0,
        ),
    ];

    for (case, created_with, set_to) in rows {
        let router = router();
        let name = "updated-signin-role";
        create_role(&router, case, name, created_with).await;

        let params = vec![
            param("RoleName", name),
            param("MaxSigninSessionDuration", &set_to.to_string()),
        ];
        let (status, body) = call(&router, "UpdateRole", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateRole must succeed, got {status}: {body}"
        );
        let reported = reported_duration(&router, case, name).await;
        assert_eq!(
            reported,
            set_to.to_string(),
            "case {case:?}: expected the duration the update set, got {reported:?}"
        );

        // Cleared: "if this setting is not set, the existing session duration behavior
        // applies", so the role reads back at the duration that applies to a role with no
        // setting of its own.
        let params = vec![
            param("RoleName", name),
            param("ResetMaxSigninSessionDuration", "true"),
        ];
        let (status, body) = call(&router, "UpdateRole", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the reset must succeed, got {status}: {body}"
        );
        let reported = reported_duration(&router, case, name).await;
        assert_eq!(
            reported, DEFAULT_SIGNIN_SESSION_SECONDS,
            "case {case:?}: a cleared setting must read back as the default that applies, got \
             {reported:?}"
        );
    }
}
