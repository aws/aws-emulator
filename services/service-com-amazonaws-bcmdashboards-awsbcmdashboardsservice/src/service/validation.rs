// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands [`Refusal`] to
//! [`crate::service`] STRUCTURALLY — one `Violation` per offending member, carrying the
//! dotted path it sits at, what it failed and what it held — because no model records the
//! sentence a service says.
//!
//! The sentence is the standard AWS constraint template: `N validation error(s) detected:
//! Value '<the value the request submitted>' at '<member path>' failed to satisfy constraint:
//! <requirement>`. The value half is the template's leading slot, and whether a class fills it
//! is a fact of the CLASS: a string's `@length` or `@pattern` states the string it was handed
//! and an absent member the `null` it was, while a NUMBER outside its member's declared
//! `@range` states NO value — the clause names the member path and the modelled bound alone —
//! as does a COLLECTION over its `@length`, which has no scalar rendering to quote.
//!
//! WHAT SETTLED the numeric class: the captured page-size refusal of `ListDashboards` the
//! replay gate walks carries the value-withholding form for a number above the declared
//! maximum, and only that form replays clean. A reader asked to quote the number for this
//! class again should replay that transcript first.
//!
//! That is a whole class rather than one member of one operation: every `@range`-constrained
//! member of this surface states the member and the bound alone, at whichever end of the
//! range and at whatever depth the member sits.
//!
//! The envelope, its error count, the clause, the member paths, the value half and every
//! constraint class's requirement sentence belong to
//! [`service_common::validation_message`] — the shared home for this
//! wording, which also quotes a `@pattern` requirement without the pair of whole-value anchors
//! the model wraps it in (the CHECK is unchanged: it still runs the model's pattern as
//! written, so only the rendering drops the pair) — and to the framework behind it. None of
//! them is spelled here, so this service cannot word a constraint differently from the
//! services that state the same sentence; the one thing this seam chooses is WHICH class
//! withholds its value half.
//! `tests/all/range_refusal_wording.rs` pins the range clause over the
//! wire and `tests/all/refused_value_echo.rs` pins it over the whole numeric domain a declared
//! range refuses, so the rule is stated over the whole catalogue rather than read back from
//! the two classes it was written for.

use service_common::validation_message::aws_validation_refusal_withholding_violations;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own status and code, and nothing about it is this service's
/// to word. The code travels with the message and stays the modelled `ValidationException`
/// (HTTP 400) a client branches on.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    aws_validation_refusal_withholding_violations(refusal, states_no_value)
}

/// Whether the clause stating `violation` leaves its value half out.
///
/// The NUMERIC range classes do: a number outside the range its member declares is stated with
/// the member path and the bound it broke alone. Every other class keeps the half the shared
/// layer gives it — a string's `@length` or `@pattern` the string it was handed, an absent
/// member the `null` it was, and a collection over its `@length` no value, for that class's own
/// reason.
fn states_no_value(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some(value.to_owned()),
            sensitive: false,
        }
    }

    /// Either end of a declared range is stated with the member it sat at and the bound it
    /// broke and NO value — whatever the magnitude or sign of what was submitted and at
    /// whatever depth the member sits. The wire-level counterpart, over real operations and
    /// real members, is `tests/all/range_refusal_wording.rs`.
    #[test]
    fn a_range_clause_names_its_member_and_its_bound_and_states_no_value() {
        for (path, kind, submitted, requirement) in [
            (
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "101",
                "Member must have value less than or equal to 100",
            ),
            (
                "maxResults",
                ViolationKind::MinValue("1".to_owned()),
                "0",
                "Member must have value greater than or equal to 1",
            ),
            (
                "widgets.1.member.width",
                ViolationKind::MaxValue("6".to_owned()),
                "7",
                "Member must have value less than or equal to 6",
            ),
            (
                "widgets.1.member.height",
                ViolationKind::MinValue("4".to_owned()),
                "-7",
                "Member must have value greater than or equal to 4",
            ),
            (
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "2147483647",
                "Member must have value less than or equal to 100",
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![violation(
                path,
                kind.clone(),
                submitted,
            )]))
            .expect("an input-constraint refusal is this service's to state");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy \
                 constraint: {requirement}"
            );
            assert_eq!(
                stated.message, expected,
                "case {path} {kind:?} of {submitted:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// The value half every constraint CLASS states, over the whole catalogue of classes the
    /// runtime reports — `smithy_server_runtime::ViolationKind`'s own variants
    /// (`MissingRequiredMember`, `MinLength`, `MaxLength`, `MinValue`, `MaxValue`, `Pattern`,
    /// `EnumValue`, `UniqueItems`), which is where a class is declared and therefore the only
    /// place the catalogue can be read from.
    ///
    /// Each row holds the same member and the same submitted value, so the class is the only
    /// thing that varies between them: the two NUMERIC range classes state no value, every
    /// other class states what the request submitted, or the `null` an absent member was.
    #[test]
    fn every_class_states_the_value_half_of_its_class() {
        /// The value half a clause opens with when the class states what was submitted.
        const SUBMITTED_HALF: &str = "Value '101' ";
        /// The value half an absent member's clause opens with.
        const NULL_HALF: &str = "Value null ";
        /// The opening of a clause that states no value at all.
        const NO_HALF: &str = "Value ";

        for (kind, submitted, half, requirement) in [
            (
                ViolationKind::MissingRequiredMember,
                None,
                NULL_HALF,
                "Member must not be null".to_owned(),
            ),
            (
                ViolationKind::MinLength(4),
                Some("101"),
                SUBMITTED_HALF,
                "Member must have length greater than or equal to 4".to_owned(),
            ),
            (
                ViolationKind::MaxLength(2),
                Some("101"),
                SUBMITTED_HALF,
                "Member must have length less than or equal to 2".to_owned(),
            ),
            (
                ViolationKind::MinValue("1000".to_owned()),
                Some("101"),
                NO_HALF,
                "Member must have value greater than or equal to 1000".to_owned(),
            ),
            (
                ViolationKind::MaxValue("100".to_owned()),
                Some("101"),
                NO_HALF,
                "Member must have value less than or equal to 100".to_owned(),
            ),
            (
                ViolationKind::Pattern("^[a-z]+$".to_owned()),
                Some("101"),
                SUBMITTED_HALF,
                "Member must satisfy regular expression pattern: [a-z]+".to_owned(),
            ),
            (
                ViolationKind::EnumValue(vec!["DASHBOARD".to_owned(), "REPORT".to_owned()]),
                Some("101"),
                SUBMITTED_HALF,
                "Member must satisfy enum value set: [DASHBOARD, REPORT]".to_owned(),
            ),
            (
                ViolationKind::UniqueItems,
                Some("101"),
                SUBMITTED_HALF,
                "Member must have unique values".to_owned(),
            ),
        ] {
            let offending = Violation {
                path: "maxResults".to_owned(),
                kind: kind.clone(),
                value: submitted.map(str::to_owned),
                sensitive: false,
            };
            let stated = refused(&Refusal::Invalid(vec![offending]))
                .expect("an input-constraint refusal is this service's to state");
            let expected = format!(
                "1 validation error detected: {half}at 'maxResults' failed to satisfy \
                 constraint: {requirement}"
            );
            assert_eq!(
                stated.message, expected,
                "case {kind:?} of {submitted:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// Every STRING class states its value the same way: what the request submitted, and
    /// an absent member the `null` it was.
    #[test]
    fn another_class_states_its_value() {
        for (kind, expected) in [
            (
                ViolationKind::MinLength(20),
                "Value '101' at 'arn' failed to satisfy constraint: Member must have length \
                 greater than or equal to 20",
            ),
            (
                ViolationKind::MaxLength(50),
                "Value '101' at 'arn' failed to satisfy constraint: Member must have length \
                 less than or equal to 50",
            ),
            (
                ViolationKind::Pattern("^[0-9a-f]{32}$".to_owned()),
                "Value '101' at 'arn' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: [0-9a-f]{32}",
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![violation("arn", kind.clone(), "101")]))
                .expect("an input-constraint refusal is this service's to state");
            let expected = format!("1 validation error detected: {expected}");
            assert_eq!(
                stated.message, expected,
                "case {kind:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }

        let absent = Violation {
            path: "name".to_owned(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let stated = refused(&Refusal::Invalid(vec![absent]))
            .expect("an absent required member is a constraint refusal");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value null at 'name' failed to satisfy constraint: \
             Member must not be null",
            "an absent member states the null it was, got {:?}",
            stated.message
        );
    }

    /// A COLLECTION over its `@length` states no value, which is the shared layer's own rule:
    /// the walk's own summary of a list is not anything a caller submitted, and a list has no
    /// scalar rendering to quote.
    #[test]
    fn a_collection_length_clause_states_no_value() {
        let stated = refused(&Refusal::Invalid(vec![violation(
            "widgets",
            ViolationKind::MaxLength(20),
            "21 items",
        )]))
        .expect("an input-constraint refusal is this service's to state");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'widgets' failed to satisfy constraint: \
             Member must have length less than or equal to 20",
            "a collection states the member and the bound alone, got {:?}",
            stated.message
        );
    }

    /// One request breaking a range AND another class states each clause under one envelope,
    /// each in the form of its own class.
    #[test]
    fn each_class_states_its_clause_under_one_envelope() {
        let stated = refused(&Refusal::Invalid(vec![
            violation("maxResults", ViolationKind::MaxValue("100".to_owned()), "101"),
            violation("nextToken", ViolationKind::MinLength(1), ""),
        ]))
        .expect("an input-constraint refusal is this service's to state");
        assert_eq!(
            stated.message,
            "2 validation errors detected: Value at 'maxResults' failed to satisfy \
             constraint: Member must have value less than or equal to 100; Value '' at \
             'nextToken' failed to satisfy constraint: Member must have length greater than \
             or equal to 1",
            "each class states its own clause, got {:?}",
            stated.message
        );
    }

    /// An authentication refusal is not this service's to word, and the code a constraint
    /// refusal travels with stays the modelled one.
    #[test]
    fn only_an_input_constraint_refusal_is_reworded() {
        assert_eq!(
            refused(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
        let chosen = refused(&Refusal::Invalid(vec![violation(
            "maxResults",
            ViolationKind::MaxValue("100".to_owned()),
            "101",
        )]))
        .expect("an input-constraint refusal is reworded");
        assert_eq!(
            chosen.code, "ValidationException",
            "the code stays the modelled one, got {:?}",
            chosen.code
        );
    }
}
