// SPDX-License-Identifier: CC0-1.0

//! The REQUIREMENT each of this model's `@pattern`s states, applied to a request even where
//! no regular-expression engine of this tree compiles the expression's text.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit
//! is refused before any state the service holds is looked at, in that service's constraint
//! envelope naming the member and quoting the expression. That holds for every expression
//! this model declares.
//!
//! # Why a class and not the expression's text
//!
//! The framework's constraint walk compiles a `@pattern` with the `regex` crate and treats
//! one it cannot compile as SATISFIED, and so does the look-around-capable engine behind
//! [`::service_common::unapplied_patterns`]: an expression NEITHER compiles admits every
//! value. Every text member of this model carries such an expression. Two things in their
//! text put them out of reach:
//!
//! * a NEGATIVE LOOK-AHEAD, `(?!\s*$)` (and `(?!\s+$)` on a description), which the `regex`
//!   crate has no look-around for; and
//! * a character class spelled in UTF-16 SURROGATE HALVES
//!   (`[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDBFF-\uDC00\uDFFF\t]`, the model's way of writing
//!   "any character above the control range, the astral planes included"), whose halves are
//!   no Unicode scalar value, so the engines that do have look-around will not compile the
//!   class either.
//!
//! So the requirement those expressions state is applied as what it IS — a pass over the
//! value ([`::service_common::unapplied_patterns::AdmittedValues`]) — through the shared
//! entry point for a requirement a validator applies and a published expression leaves
//! unenforced ([`::service_common::unapplied_patterns::violations_outside_the_applied_class`]).
//! Nothing about the refusal is this module's: the clause quotes the member's DECLARED
//! expression, and the envelope, the error code and the status stay
//! [`super::modelled_refusals`]'s.
//!
//! Each class below is read off the expression keyed beside it and nothing else, so a
//! member's requirement here cannot say more than the model does: the look-ahead decides the
//! BLANK value, and the character class decides which characters the rest may hold.

use ::service_common::unapplied_patterns::AdmittedValues;

/// The expression every NAME-like member of this model declares: a value that is not blank,
/// made of characters above the control range.
///
/// Declared by `CollaborationName`, `DisplayName` and `GenericResourceName`
/// (`smithy_query(query="operation",operation="UpdateCollaboration")` and
/// `…="CreateIdNamespaceAssociation"` report it on `name`, `creatorDisplayName` and their
/// siblings), so one entry covers every member that carries it.
pub(super) const NOT_BLANK_TEXT: &str =
    r"^(?!\s*$)[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDBFF-\uDC00\uDFFF\t]*$";

/// The expression a DESCRIPTION-like member declares: the same character class with the two
/// line terminators added, and a look-ahead that reserves a value made ONLY of whitespace
/// while admitting the empty string (`\s+` requires at least one character where the name
/// expression's `\s*` does not).
///
/// Declared by `CollaborationDescription`
/// (`smithy_query(query="operation",operation="UpdateCollaboration")` on `description`).
pub(super) const NOT_ALL_WHITESPACE_TEXT: &str =
    r"^(?!\s+$)[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDBFF-\uDC00\uDFFF\t\r\n]*$";

/// The expression a `ResourceDescription` declares: the description class with NO look-ahead,
/// so a blank value is admitted and only the characters are constrained
/// (`smithy_query(query="operation",operation="CreateIdNamespaceAssociation")` on
/// `description`).
pub(super) const ANY_TEXT: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDBFF-\uDC00\uDFFF\t\r\n]*$";

/// Which values the requirement `declared` states admits, or `None` for an expression this
/// service leaves to the engines that compile it.
///
/// Keyed by the expression's own text, so the class answered for a member is the one its
/// model declares and a member whose expression is not among these is untouched.
pub(super) fn applied_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        NOT_BLANK_TEXT => Some(|value| !is_blank(value) && in_text_class(value, false)),
        NOT_ALL_WHITESPACE_TEXT => {
            Some(|value| (value.is_empty() || !is_blank(value)) && in_text_class(value, true))
        }
        ANY_TEXT => Some(|value| in_text_class(value, true)),
        _ => None,
    }
}

/// Whether `value` is made of whitespace alone — what the look-ahead of the two expressions
/// above reserves.
///
/// Whitespace is the ASCII set `\s` means to the engine an ECMA-262 expression is written
/// for: space, tab, line feed, vertical tab, form feed and carriage return. The empty string
/// is blank by this reading, which is what `\s*$` matches and `\s+$` does not.
fn is_blank(value: &str) -> bool {
    value
        .chars()
        .all(|held| matches!(held, ' ' | '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r'))
}

/// Whether every character of `value` is one the model's character class admits: the
/// printable range from the space up, the astral planes the model writes as its surrogate
/// halves, and a tab — plus the two line terminators for the members whose class lists them
/// (`with_line_breaks`).
///
/// The class excludes the control characters BELOW the space, the tab apart, which is the one
/// requirement its text states beyond the look-ahead. A surrogate half is no Unicode scalar
/// value, so no value a request can carry is one: what those halves describe in a UTF-16
/// expression is the pairs that encode a character above `U+FFFF`, which is why the astral
/// range is admitted here.
fn in_text_class(value: &str, with_line_breaks: bool) -> bool {
    value.chars().all(|held| match held {
        '\u{0020}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}' | '\t' => {
            true
        }
        '\r' | '\n' => with_line_breaks,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the class answered for an expression admits exactly what that expression
    /// states. The rows span what each expression decides: the blank value (and the empty
    /// string, which the two look-aheads read differently), a value with whitespace inside
    /// it, a character below the space, a line terminator, and a character above `U+FFFF`.
    #[test]
    fn each_declared_expression_is_read_as_the_class_it_states() {
        let rows: [(&str, &str, &str, bool); 15] = [
            ("a plain name", NOT_BLANK_TEXT, "people-link", true),
            ("a name with inner spaces", NOT_BLANK_TEXT, " a name ", true),
            ("a name with a tab", NOT_BLANK_TEXT, "a\tname", true),
            ("an astral name", NOT_BLANK_TEXT, "team \u{1F600}", true),
            ("a blank name", NOT_BLANK_TEXT, "   ", false),
            ("an empty name", NOT_BLANK_TEXT, "", false),
            ("a name with a line feed", NOT_BLANK_TEXT, "one\ntwo", false),
            ("a name with a control character", NOT_BLANK_TEXT, "one\u{0007}", false),
            ("a plain description", NOT_ALL_WHITESPACE_TEXT, "about this", true),
            ("an empty description", NOT_ALL_WHITESPACE_TEXT, "", true),
            ("a multi-line description", NOT_ALL_WHITESPACE_TEXT, "one\r\ntwo", true),
            ("a blank description", NOT_ALL_WHITESPACE_TEXT, " \t ", false),
            ("a description with a control character", NOT_ALL_WHITESPACE_TEXT, "a\u{0000}", false),
            ("a blank resource description", ANY_TEXT, "  ", true),
            ("a resource description with a control character", ANY_TEXT, "a\u{0001}", false),
        ];

        for (label, declared, value, admitted) in rows {
            let class = applied_class(declared)
                .unwrap_or_else(|| panic!("case {label:?}: {declared:?} states a class"));
            let answered = class(value);
            assert_eq!(
                answered, admitted,
                "case {label:?}: expected {value:?} to be admitted={admitted}, got {answered}"
            );
        }
    }

    /// RULE: an expression this service states no class for is left to the engines that
    /// compile it — the identifier expressions the `regex` crate reads as written.
    #[test]
    fn an_expression_with_no_class_is_left_alone() {
        for declared in [
            // `CollaborationIdentifier`, from
            // `smithy_query(query="operation",operation="UpdateCollaboration")`.
            r"^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
            // `AccountId`, from `smithy_query(query="shape",shape="MemberSpecification")`.
            r"^\d+$",
        ] {
            assert!(
                applied_class(declared).is_none(),
                "{declared:?} must be left to the engine that compiles it"
            );
        }
    }
}
