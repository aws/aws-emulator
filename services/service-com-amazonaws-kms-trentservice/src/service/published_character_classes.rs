// SPDX-License-Identifier: CC0-1.0

//! The character class the front door holds a custom key store's NAME to, which this
//! service's model does not declare.
//!
//! # The rule
//!
//! The validator in front of this service measures a member against a character class the
//! model states nothing about, so a value the model's own constraints admit is still refused
//! as invalid input: a custom key store's name must be a non-empty run of PRINTABLE ASCII.
//! Such a value is refused before any state is looked at, with the `@pattern` requirement of
//! the refusal envelope quoting the class as the front door publishes it (`[ -~]+`), counted
//! together with every other clause the same request earns — a value that breaks the class
//! AND the member's declared `@length` is ONE refusal of two clauses — and the clause about
//! the class is stated before that member's bound clauses
//! ([`super::stated_clause_order`]).
//!
//! The class belongs to the SHAPE a member targets, so it holds for every member of every
//! operation that names a custom key store's name, and the CHECK is a linear read of the
//! value rather than a match: the class is a character class, and the expression above is
//! what a clause QUOTES for it.
//!
//! # Which members
//!
//! The two members that target `com.amazonaws.kms#CustomKeyStoreNameType`
//! (`smithy_query(query="operation",operation="CreateCustomKeyStore,UpdateCustomKeyStore")`:
//! `CreateCustomKeyStore$CustomKeyStoreName` and
//! `UpdateCustomKeyStore$NewCustomKeyStoreName`, both `@length(1..256)` and neither carrying
//! a `@pattern`), spelled as the validating walk spells a member path.
//!
//! # Evidence
//!
//! The recorded refusal of an EMPTY new name for a custom key store
//! (`kms-update-custom-key-store-name-length-bound#task#3` of the `simparity-wire-aws-v1`
//! corpus) carries two clauses about that one member: the class first, quoted `[ -~]+`, then
//! the declared minimum length. The model declares only the second, so without the class a
//! caller is told its value broke one rule where AWS says it broke two — and a value that is
//! long enough but not printable ASCII is not refused at all.
//!
//! # Where it is applied
//!
//! The per-operation layer ([`super::submitted_collections`]), which is the only place that
//! has the REQUEST: a class the model does not declare reaches no validating walk, so the
//! value has to be read from the request itself, and a request that breaks the class while
//! satisfying every modelled constraint is refused there rather than served.

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::path;
use smithy_server_runtime::{Violation, ViolationKind};

/// The expression a clause quotes for the class below: printable ASCII, one character or
/// more, as the front door publishes it — the text the recorded refusal carries, which is
/// not anchored.
const PRINTABLE_ASCII: &str = "[ -~]+";

/// The member paths this class is applied at: the members that target
/// `com.amazonaws.kms#CustomKeyStoreNameType` (see the module docs), as the validating walk
/// spells a path.
const NAMED_MEMBERS: [&str; 2] = ["customKeyStoreName", "newCustomKeyStoreName"];

/// Whether `value` is what the class admits: at least one character, and every character
/// printable ASCII — the space through the tilde, which is what the expression above states.
///
/// A linear read of the value and no match at all, so a caller's value buys one pass.
fn printable_ascii(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|held| (' '..='~').contains(&held))
}

/// Whether `schema` declares a member this class is applied at — read before a request is
/// opened, so an operation that names no such member costs nothing.
pub(super) fn declared_by(schema: &'static Schema) -> bool {
    schema.members().iter().any(|member| {
        member
            .member_name()
            .is_some_and(|name| NAMED_MEMBERS.contains(&path::member(name).as_str()))
    })
}

/// Every violation the values `leaves` carries earn from the class above: one per member the
/// class is applied at whose submitted value it does not admit.
///
/// `leaves` are the scalar values the request carried, keyed by the member path the
/// validating walk reports a member at
/// (`service_common::validation::submitted_request_leaves`), so the path a clause names is
/// the same path every other clause of the same refusal is named by. The clause quotes the
/// value the caller submitted, exactly as the walk's own clauses do.
pub(super) fn violations_in(leaves: &[(String, String)]) -> Vec<Violation> {
    leaves
        .iter()
        .filter(|(at, value)| NAMED_MEMBERS.contains(&at.as_str()) && !printable_ascii(value))
        .map(|(at, value)| Violation {
            path: at.clone(),
            kind: ViolationKind::Pattern(PRINTABLE_ASCII.to_string()),
            value: Some(value.clone()),
            sensitive: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value the class refuses earns one clause naming the member, quoting the value
    /// and stating the published expression; every value it admits earns none.
    #[test]
    fn a_value_outside_the_class_earns_one_clause_quoting_the_expression() {
        // (case, the value submitted, whether the class admits it)
        let cases: [(&str, &str, bool); 8] = [
            ("the empty name the recording carries", "", false),
            ("a name of printable ASCII", "a key store", true),
            ("one printable character", "x", true),
            ("the class's own boundaries", " ~", true),
            ("a name holding a tab", "a\tstore", false),
            ("a name holding a newline", "a\nstore", false),
            ("a name holding a character past ASCII", "störe", false),
            ("a name holding a control character", "store\u{7f}", false),
        ];

        for (case, value, admitted) in cases {
            let found = violations_in(&[("newCustomKeyStoreName".to_string(), value.to_string())]);
            assert_eq!(
                found.is_empty(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {found:?}"
            );
            if let Some(violation) = found.first() {
                assert_eq!(
                    violation.message(),
                    format!(
                        "Value '{value}' at 'newCustomKeyStoreName' failed to satisfy \
                         constraint: Member must satisfy regular expression pattern: \
                         {PRINTABLE_ASCII}"
                    ),
                    "case {case:?}: expected the published expression, got {violation:?}"
                );
            }
        }
    }

    /// The class is applied at every member that targets the name shape, and at no other
    /// member: a value of some other member is left to the constraints the model declares.
    #[test]
    fn the_class_is_applied_at_the_members_that_target_the_name_shape() {
        for member in NAMED_MEMBERS {
            let found = violations_in(&[(member.to_string(), String::new())]);
            assert_eq!(
                found.len(),
                1,
                "case {member:?}: expected one clause, got {found:?}"
            );
        }

        for member in ["customKeyStoreId", "cloudHsmClusterId", "keyId", "description"] {
            let found = violations_in(&[(member.to_string(), "\u{7f}".to_string())]);
            assert!(
                found.is_empty(),
                "case {member:?}: expected no clause from this class, got {found:?}"
            );
        }
    }

    /// The operations whose input declares one of those members are recognised from the
    /// schema, and no other operation's input is.
    #[test]
    fn only_the_operations_declaring_such_a_member_are_read() {
        assert!(
            declared_by(crate::ops::types::UPDATE_CUSTOM_KEY_STORE_INPUT_SCHEMA),
            "an update's input declares the new-name member"
        );
        assert!(
            declared_by(crate::ops::types::CREATE_CUSTOM_KEY_STORE_INPUT_SCHEMA),
            "a create's input declares the name member"
        );
        assert!(
            !declared_by(crate::ops::types::DECRYPT_INPUT_SCHEMA),
            "a decrypt's input declares no such member"
        );
        assert!(
            !declared_by(crate::ops::types::CONNECT_CUSTOM_KEY_STORE_INPUT_SCHEMA),
            "a connect names a key store by id and carries no name member"
        );
    }
}
