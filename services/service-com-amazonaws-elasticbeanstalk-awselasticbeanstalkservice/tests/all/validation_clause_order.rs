// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service states the clauses of one constraint refusal in.
//!
//! RULE under test: when a request breaks a requirement of more than one MEMBER, the
//! `"<N> validation error(s) detected: …"` envelope states one clause per failing member in
//! the order the front door enumerates what it found — the order of the hash table it holds
//! a refusal's findings in, keyed on the member path — which is neither the input shape's
//! member order nor the order the request carried the members in. A refusal of an
//! `UpdateEnvironment` whose `EnvironmentName` and `ApplicationName` both break their
//! `@length` maximum is recorded stating the ENVIRONMENT's clause first, where that input
//! shape declares `ApplicationName` before `EnvironmentName`
//! (`smithy_query(query="operation",operation="UpdateEnvironment")`), so the order is read
//! off neither.
//!
//! The rows span what the rule generalises over: which operation was called, which
//! constraint classes the members broke (two length ceilings, a length floor beside a
//! ceiling), and — for each pair — BOTH orders the request can carry the two members in,
//! which the stated order must be independent of.
//!
//! The clause text itself belongs to `request_refusals.rs`, which pins the envelope and the
//! requirement sentences; this suite adds only the order they are joined in. The harness is
//! the one `lifecycle.rs` owns in this same test binary.

use crate::harness::Emulator;

/// The modelled maximum of `ApplicationName` (`len 1..100`) and of `EnvironmentName`
/// (`len 4..40`), and the modelled minimum of `EnvironmentName`, from those members' own
/// constraints in this service's Smithy model.
const APPLICATION_NAME_MAX: usize = 100;
/// See [`APPLICATION_NAME_MAX`].
const ENVIRONMENT_NAME_MAX: usize = 40;
/// See [`APPLICATION_NAME_MAX`].
const ENVIRONMENT_NAME_MIN: usize = 4;
/// The modelled maximum of `Description` (`len 0..200`).
const DESCRIPTION_MAX: usize = 200;

/// The clause the framework states for a value over a `@length` maximum.
///
/// `pub(crate)` so a sibling suite asserting the clauses of one refusal states them through
/// THIS function rather than keeping a second copy of the wording.
pub(crate) fn over_maximum(value: &str, member: &str, maximum: usize) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must have length \
         less than or equal to {maximum}"
    )
}

/// The clause the framework states for a value under a `@length` minimum. `pub(crate)` for
/// the reason [`over_maximum`] is.
pub(crate) fn under_minimum(value: &str, member: &str, minimum: usize) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must have length \
         greater than or equal to {minimum}"
    )
}

/// The whole message a refusal stating `clauses` carries, in the order given.
fn envelope(clauses: &[String]) -> String {
    format!(
        "{} validation errors detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// Call `action` with `params` and answer the refusal's message, failing `case` unless it
/// was refused 400 `ValidationError`.
async fn refused_message(
    emulator: &Emulator,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let refused = emulator.call(action, params).await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400, got {} and body {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code(),
        "ValidationError",
        "case {case:?}: expected ValidationError, got {:?} in body {}",
        refused.error_code(),
        refused.body
    );
    refused.error_message()
}

/// RULE: the two clauses of an `UpdateEnvironment` refusal are stated with the
/// environment's member first, whichever order the request carried the two members in.
#[tokio::test]
async fn two_failing_members_are_stated_in_the_front_doors_own_order() {
    let emulator = Emulator::new();

    let application = "a".repeat(APPLICATION_NAME_MAX + 1);
    let environment = "e".repeat(ENVIRONMENT_NAME_MAX + 1);
    let expected = envelope(&[
        over_maximum(&environment, "environmentName", ENVIRONMENT_NAME_MAX),
        over_maximum(&application, "applicationName", APPLICATION_NAME_MAX),
    ]);

    for (case, params) in [
        (
            "the application named first on the wire",
            vec![
                ("ApplicationName", application.as_str()),
                ("EnvironmentName", environment.as_str()),
            ],
        ),
        (
            "the environment named first on the wire",
            vec![
                ("EnvironmentName", environment.as_str()),
                ("ApplicationName", application.as_str()),
            ],
        ),
    ] {
        let message = refused_message(&emulator, case, "UpdateEnvironment", &params).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE, the half that holds for every pair: the order is a property of the MEMBERS that
/// failed, so one request's clauses are stated the same way whichever order it carried them
/// in and whatever each member broke.
#[tokio::test]
async fn the_stated_order_does_not_depend_on_the_order_the_request_carried_the_members() {
    let emulator = Emulator::new();

    let short_environment = "e".repeat(ENVIRONMENT_NAME_MIN - 1);
    let long_description = "d".repeat(DESCRIPTION_MAX + 1);
    let long_application = "a".repeat(APPLICATION_NAME_MAX + 1);

    /// One pair of failing members, the request they are sent in, and the clause each of
    /// them earns.
    struct Pair<'r> {
        case: &'r str,
        action: &'r str,
        /// The two members whose values break a requirement, in one of the two orders a
        /// request can carry them in.
        members: [(&'r str, &'r str); 2],
        /// The members the request carries beside them, well formed.
        extra: Vec<(&'r str, &'r str)>,
        /// The clause each failing member earns, in no particular order.
        clauses: [String; 2],
    }

    let rows = vec![
        Pair {
            case: "a launch whose name is under its floor and whose description is over its \
                   ceiling",
            action: "CreateEnvironment",
            members: [
                ("EnvironmentName", short_environment.as_str()),
                ("Description", long_description.as_str()),
            ],
            // `ApplicationName` is `@required`, and well formed here: a request missing it
            // is refused for the absence instead, which is another rule.
            extra: vec![("ApplicationName", "clause-order-app")],
            clauses: [
                under_minimum(&short_environment, "environmentName", ENVIRONMENT_NAME_MIN),
                over_maximum(&long_description, "description", DESCRIPTION_MAX),
            ],
        },
        Pair {
            case: "a launch whose application name is over its ceiling and whose environment \
                   name is under its floor",
            action: "CreateEnvironment",
            members: [
                ("ApplicationName", long_application.as_str()),
                ("EnvironmentName", short_environment.as_str()),
            ],
            extra: Vec::new(),
            clauses: [
                over_maximum(&long_application, "applicationName", APPLICATION_NAME_MAX),
                under_minimum(&short_environment, "environmentName", ENVIRONMENT_NAME_MIN),
            ],
        },
    ];

    for Pair {
        case,
        action,
        members,
        extra,
        clauses,
    } in rows
    {
        let mut forwards: Vec<(&str, &str)> = members.to_vec();
        let mut backwards: Vec<(&str, &str)> = members.iter().rev().copied().collect();
        forwards.extend(extra.iter().copied());
        backwards.extend(extra.iter().copied());
        let stated = refused_message(&emulator, case, action, &forwards).await;
        let restated = refused_message(&emulator, case, action, &backwards).await;
        assert_eq!(
            stated, restated,
            "case {case:?}: the stated order must not follow the wire order, got {stated:?} and \
             {restated:?}"
        );
        // Both members earned their clause, and the envelope counts the two.
        for clause in &clauses {
            assert!(
                stated.contains(clause.as_str()),
                "case {case:?}: expected the message to carry {clause:?}, got {stated:?}"
            );
        }
        assert!(
            stated.starts_with("2 validation errors detected: "),
            "case {case:?}: expected a two-clause envelope, got {stated:?}"
        );
    }
}
