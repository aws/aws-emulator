// SPDX-License-Identifier: CC0-1.0

//! The length bound a string member's target shape declares, and the refusal a
//! value outside it carries.
//!
//! A `@length` maximum is a MODELLED constraint on the request, so a value
//! outside it is not a business-rule refusal of a well-formed request: it is a
//! request that does not satisfy the API's own declared input contract, refused
//! by request validation ahead of the operation. That refusal is stated the way
//! every AWS service's request validation states one — HTTP 400, error code
//! `ValidationException`, and the clause
//! `N validation error(s) detected: Value '<value>' at '<member>' failed to
//! satisfy constraint: <requirement>` — rather than as one of the error shapes
//! the operation models, which a client reads as the service having judged a
//! well-formed request.
//!
//! The envelope, the clause and the requirement sentence are the shared ones
//! ([`::service_common::validation_message`] over the framework's own
//! [`Violation`]), so this service states a constraint the SAME way the
//! framework's own walk states the constraints the model declares as traits —
//! which is what makes the bound hold identically whether it is checked here or
//! ahead of this crate. The member is named as the REQUEST spells it (the
//! member's `jsonName`), because that is the name a caller has to fix.
//!
//! The echo is the value the caller submitted, held to the one refusal-echo
//! ceiling of this tree ([`::service_common::validation::quoted_echo`]), so
//! neither the message nor the allocation behind it is sized by the request.
//! The CHECK is always made against the value as submitted, never against that
//! rendering.
//!
//! A shared check that applies rules of BOTH kinds — a modelled constraint and a
//! rule of the service — hands its message back with the class it belongs to
//! ([`RequestRefusal`]), so the handler carrying it cannot state one as the
//! other.
//!
//! A bound this emulator CHOSE, on a member whose target shape declares none, is
//! not part of that contract and keeps the operation's own modelled client error
//! and this service's own wording ([`chosen_length`]).

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

/// Which of the two refusals a check this service makes itself answers with.
///
/// The distinction is the one a client acts on, and it is not about which check
/// failed but about WHAT failed: a value outside a constraint the model declares
/// makes the REQUEST invalid, so it is refused by request validation
/// ([`Self::Validation`] — 400 `ValidationException`, through
/// [`crate::scaffolded::Scaffolded::validation`]), while a well-formed request
/// that breaks a rule of the service is judged by the operation and refused with
/// one of the error shapes that operation models ([`Self::Modelled`]). A shared
/// check that applies rules of both kinds — the settings of one resource, the
/// entries of one list — therefore hands its message back classified rather than
/// as bare text, so the handler carrying it cannot state the one as the other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestRefusal {
    /// The request does not satisfy a constraint the model declares for it.
    Validation(String),
    /// The request is well formed and breaks a rule of the service.
    Modelled(String),
}

/// A bare message is the operation's OWN refusal: that is what every rule of the
/// service states, so only the constraint checks name their class explicitly and
/// `?` carries the rest through unchanged.
impl From<String> for RequestRefusal {
    fn from(message: String) -> Self {
        Self::Modelled(message)
    }
}

/// Check a string member against a length bound this EMULATOR chose rather than
/// one the model declares, answering the message that refusal carries: the
/// member, the bound and the length that broke it.
///
/// A member whose target shape is a bare `__string` carries no modelled length
/// at all, so a bound on it is this emulator's own convention — what it stores
/// for such a member — and not part of the API's declared input contract. A
/// request outside it is therefore well formed, and the operation that refuses
/// it says so in its OWN modelled client error with its own wording: stating the
/// framework's constraint clause there would report a `@length` the model does
/// not declare, and name a request-validation failure AWS's validation layer
/// cannot produce for that member. [`bounded_length`] is the rule for a bound
/// the model DOES state.
///
/// Length is counted in characters, as the modelled rule counts it, and a member
/// the request did not carry is `None` and asks for no change, so it breaks no
/// bound.
pub fn chosen_length(
    member: &str,
    value: Option<&str>,
    min: usize,
    max: usize,
) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    let len = value.chars().count();
    if len >= min && len <= max {
        return Ok(());
    }
    Err(format!(
        "{member} must be between {min} and {max} characters long, but was {len}"
    ))
}

/// Check a string member against the length bounds its target shape names,
/// answering the message that refusal carries: the member as the request spelled
/// it, the value it submitted and the bound it broke.
///
/// ONE copy of that length rule and of its wording, so the operations that
/// check the same member of the same resource against the same bound — a
/// create and the update beside it — cannot drift into two readings of one
/// constraint. Length is counted in characters, which is the unit a Smithy
/// `@length` constraint counts in.
///
/// A member the request did not carry is `None` and asks for no change, so it
/// breaks no bound.
///
/// The caller answers the message as the request-validation refusal it is
/// ([`crate::scaffolded::Scaffolded::validation`]), never as one of its
/// operation's modelled business errors. A bound the model does NOT declare is
/// [`chosen_length`] instead.
pub fn bounded_length(
    member: &str,
    value: Option<&str>,
    min: usize,
    max: usize,
) -> Result<(), String> {
    let Some(value) = value else {
        return Ok(());
    };
    let len = value.chars().count();
    if len > max {
        return Err(constraint_refusal(
            member,
            value,
            ViolationKind::MaxLength(max as i64),
        ));
    }
    if len < min {
        return Err(constraint_refusal(
            member,
            value,
            ViolationKind::MinLength(min as i64),
        ));
    }
    Ok(())
}

/// The whole message a request-validation refusal of `member` carries: the
/// framework's envelope over the one clause naming the member, the value the
/// request submitted and the requirement that value broke.
///
/// Shared by every constraint this service checks itself, so the envelope and
/// the clause cannot drift between two of them. Neither is spelled here: both
/// come from the shared renderer, which reads them off the framework's own
/// rendering.
pub fn constraint_refusal(member: &str, value: &str, kind: ViolationKind) -> String {
    let clause = Violation {
        path: member.to_string(),
        kind,
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
        sensitive: false,
    }
    .message();
    ::service_common::validation_message::envelope_over(::std::slice::from_ref(&clause))
        // `envelope_over` answers `None` only for no clause at all, and there is
        // exactly one here.
        .unwrap_or_else(|| clause.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bound itself is unchanged by how the refusal is stated: a value from
    /// the floor to the ceiling breaks nothing, counted in CHARACTERS rather
    /// than bytes, and a member the request did not carry breaks nothing either.
    #[test]
    fn a_value_inside_the_declared_window_breaks_no_bound() {
        // (case, the value, the floor, the ceiling)
        let rows: [(&str, Option<&str>, usize, usize); 6] = [
            ("an absent member", None, 1, 255),
            ("the empty string where the floor is zero", Some(""), 0, 1024),
            ("at the floor", Some("c"), 1, 255),
            ("at the ceiling", Some("ccc"), 1, 3),
            ("two-byte characters at the ceiling", Some("ééé"), 1, 3),
            ("four-byte characters at the ceiling", Some("𝄞𝄞"), 1, 2),
        ];

        for (case, value, min, max) in rows {
            let got = bounded_length("name", value, min, max);
            assert!(
                got.is_ok(),
                "case {case:?}: expected {value:?} to break no bound, got {got:?}"
            );
        }
    }

    /// A value outside the window is refused with the framework's own clause:
    /// the count envelope, the value echoed as submitted, the member as the
    /// request spelled it, and the requirement for the bound that broke —
    /// whichever end it fell outside.
    #[test]
    fn a_value_outside_the_declared_window_states_the_framework_clause() {
        // (case, the member, the value, the floor, the ceiling, the requirement)
        let rows: [(&str, &str, &str, usize, usize, String); 4] = [
            (
                "past the ceiling",
                "description",
                "cccc",
                0,
                3,
                "Member must have length less than or equal to 3".to_string(),
            ),
            (
                "past the ceiling, counted in characters",
                "description",
                "éééé",
                0,
                3,
                "Member must have length less than or equal to 3".to_string(),
            ),
            (
                "below the floor",
                "name",
                "",
                1,
                255,
                "Member must have length greater than or equal to 1".to_string(),
            ),
            (
                "a nested member, below the floor",
                "eventTargets.arn",
                "",
                1,
                2048,
                "Member must have length greater than or equal to 1".to_string(),
            ),
        ];

        for (case, member, value, min, max, requirement) in rows {
            let got = bounded_length(member, Some(value), min, max);
            let expected = format!(
                "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
                 constraint: {requirement}"
            );
            assert_eq!(
                got,
                Err(expected.clone()),
                "case {case:?}: expected {expected:?}, got {got:?}"
            );
        }
    }

    /// The echo is the caller's own value, and it is held to the shared
    /// refusal-echo ceiling: a message is never sized by the request.
    #[test]
    fn the_echo_is_the_submitted_value_held_to_the_shared_ceiling() {
        let ceiling = 8;
        let submitted = "c".repeat(64 * 1024);
        let got = bounded_length("description", Some(&submitted), 0, ceiling)
            .expect_err("a value past the ceiling is refused");
        assert!(
            got.len() < submitted.len(),
            "case \"a value far past the echo ceiling\": expected a message the request does \
             not size, got {} characters for {} submitted",
            got.len(),
            submitted.len()
        );
        assert!(
            got.contains(&format!("[{} bytes]", submitted.len())),
            "case \"a value far past the echo ceiling\": expected the elision to name the \
             submitted byte count, got {got:?}"
        );
        assert!(
            got.ends_with(&format!(
                "failed to satisfy constraint: Member must have length less than or equal to \
                 {ceiling}"
            )),
            "case \"a value far past the echo ceiling\": expected the requirement to close the \
             clause, got {got:?}"
        );
    }

    /// A bound this emulator CHOSE states this service's own sentence, not the
    /// framework's constraint clause: the member, the window and the length that
    /// broke it, counted in characters.
    #[test]
    fn a_bound_this_emulator_chose_states_its_own_sentence() {
        // (case, the member, the value, the floor, the ceiling, whether it holds)
        let rows: [(&str, &str, &str, usize, usize, bool); 5] = [
            ("at the ceiling", "name", "ccc", 1, 3, true),
            ("at the floor", "name", "c", 1, 3, true),
            ("two-byte characters at the ceiling", "name", "ééé", 1, 3, true),
            ("past the ceiling", "name", "cccc", 1, 3, false),
            ("below the floor", "requestId", "", 1, 256, false),
        ];

        for (case, member, value, min, max, holds) in rows {
            let got = chosen_length(member, Some(value), min, max);
            if holds {
                assert!(
                    got.is_ok(),
                    "case {case:?}: expected {value:?} to break no bound, got {got:?}"
                );
                continue;
            }
            let expected = format!(
                "{member} must be between {min} and {max} characters long, but was {}",
                value.chars().count()
            );
            assert_eq!(
                got,
                Err(expected.clone()),
                "case {case:?}: expected {expected:?}, got {got:?}"
            );
            assert!(
                !expected.contains("validation error detected"),
                "case {case:?}: a bound the model does not declare states no constraint clause, \
                 got {expected:?}"
            );
        }
    }
}
