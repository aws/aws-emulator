// SPDX-License-Identifier: CC0-1.0

//! Where this service states a constraint broken by one ELEMENT of a list, and what that
//! clause nests.
//!
//! # The rule
//!
//! The framework's validating walk checks a list's element shape on each element and reports
//! the violation AT that element — `<list>.<1-based position>.member` — naming the one
//! requirement that failed and quoting that element. This API's refusals state such a
//! violation at the LIST MEMBER instead: the member path carries no position and no
//! collection step, the value quoted is the whole list the request carried, and the
//! requirement is EVERY constraint the element shape declares, nested inside
//! `Member must satisfy constraint: [ … ]` and closed by the presence requirement an element
//! of a list that is not `@sparse` carries. So one offending element and two are ONE field
//! violation about one member the model declares, and a caller reading `fieldList[].name` is
//! pointed at the input parameter it sent rather than at a synthetic position.
//!
//! # What is this module's
//!
//! Nothing of the sentence. The grouping, the clause and the nested wrapper come from the
//! shared home for boundary-refusal wording ([`::service_common::validation_message`]), and
//! the list a grouped clause quotes is read off the request by the wrapper that still holds
//! it ([`super::modelled_refusals`], over the collecting walk's rendered collections),
//! because no violation carries it. This module answers only which constraint set the
//! clause nests, which it reads off the schema of the operation the request named.

use ::aws_smithy_schema::Schema;
use ::service_common::validation::{list_of_element, whole_value_expression_over_inner_anchors};
use ::service_common::validation_message::{
    collection_clause, declares_map_member, element_constraint_set, element_set_requirement,
    requirement,
};
use ::smithy_server_runtime::{Violation, ViolationKind};

/// The clause this service states for a violation the walk reported at a list ELEMENT:
/// stated at the list member, quoting `quoted_collection`'s answer for it, with the element
/// shape's whole declared set nested inside.
///
/// `declaring` are the shapes the member is looked up in — the input schema of the operation
/// the request named, which is the shape that declares its own members' element constraints.
/// `None` keeps the framework's own clause: for a violation that names no element, for a
/// member those shapes declare a MAP (whose caller-chosen key may be spelled exactly like a
/// list position, so the path alone cannot tell the two apart), and for a list whose element
/// shape declares no constraint at all — there is then no set to nest.
pub(super) fn grouped_clause(
    violation: &Violation,
    declaring: &[&'static Schema],
    quoted_collection: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    let collection = list_of_element(&violation.path)?;
    if declares_map_member(declaring, collection) {
        return None;
    }
    let declared = element_constraint_set(declaring, collection)?;
    Some(collection_clause(
        collection,
        quoted_collection(collection).as_deref(),
        &element_set_requirement(&stated_set(declared)),
    ))
}

/// The set a grouped clause of this service nests, over the constraints `declared` the model
/// attaches to the list's element shape: the framework's own sentence for each
/// ([`requirement`], with a `@pattern` quoted the way every other clause of this service
/// quotes one — the expression the whole value must satisfy), closed by the PRESENCE
/// requirement an element of a list that is not `@sparse` carries.
///
/// The presence requirement is stated beside the declared constraints because no list of this
/// model is `@sparse`: every element also has to BE there, and this API's grouped clauses
/// state that requirement with the others.
fn stated_set(declared: Vec<ViolationKind>) -> Vec<String> {
    declared
        .into_iter()
        .map(|kind| match kind {
            // The CHECK used the model's expression as written; only the expression quoted
            // back is this API's.
            ViolationKind::Pattern(expression) => requirement(ViolationKind::Pattern(
                whole_value_expression_over_inner_anchors(&expression),
            )),
            other => requirement(other),
        })
        .chain(::std::iter::once(requirement(
            ViolationKind::MissingRequiredMember,
        )))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path`, for the value a request carried.
    fn broke(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some("sent".to_owned()),
            sensitive: false,
        }
    }

    /// RULE: a constraint one of a list's elements broke is stated at the LIST member, with
    /// the whole list quoted and the element shape's whole declared set nested inside.
    ///
    /// The rows span what the rule generalises over: which constraint of the element shape
    /// the value broke (its `@length` ceiling and its `@pattern` both state the same clause),
    /// which element position was at fault, and a list whose element shape carries bounds
    /// alone.
    #[test]
    fn an_element_constraint_is_stated_at_the_list_member() {
        // `TableAlias`'s declared set, as `smithy_query(query="shape", shape="TableAliasList")`
        // reports it: a `@length` maximum of 128, no declared minimum, and the alias
        // expression.
        let alias_set = "Member must satisfy constraint: [Member must have length less than \
                         or equal to 128, Member must have length greater than or equal to 0, \
                         Member must satisfy regular expression pattern: \
                         [a-zA-Z0-9_](([a-zA-Z0-9_ ]+-)*([a-zA-Z0-9_ ]+))?, Member must not \
                         be null]";
        // (case, the violation, the clause)
        let rows: [(&str, Violation, String); 4] = [
            (
                "an alias over its length ceiling",
                broke("names.1.member", ViolationKind::MaxLength(128)),
                format!("Value '[a, b]' at 'names' failed to satisfy constraint: {alias_set}"),
            ),
            (
                "an alias outside its expression",
                broke(
                    "names.2.member",
                    ViolationKind::Pattern(
                        r"^[a-zA-Z0-9_](([a-zA-Z0-9_ ]+-)*([a-zA-Z0-9_ ]+))?$".to_owned(),
                    ),
                ),
                format!("Value '[a, b]' at 'names' failed to satisfy constraint: {alias_set}"),
            ),
            (
                "a column name over its length ceiling",
                broke("allowedColumns.3.member", ViolationKind::MaxLength(128)),
                "Value '[a, b]' at 'allowedColumns' failed to satisfy constraint: Member must \
                 satisfy constraint: [Member must have length less than or equal to 128, \
                 Member must have length greater than or equal to 0, Member must satisfy \
                 regular expression pattern: [a-z0-9_](([a-z0-9_ ]+-)*([a-z0-9_ ]+))?, Member \
                 must not be null]"
                    .to_owned(),
            ),
            (
                "a tag key under its length floor, whose element declares bounds alone",
                broke("tagKeys.1.member", ViolationKind::MinLength(1)),
                "Value '[a, b]' at 'tagKeys' failed to satisfy constraint: Member must satisfy \
                 constraint: [Member must have length less than or equal to 128, Member must \
                 have length greater than or equal to 1, Member must not be null]"
                    .to_owned(),
            ),
        ];
        let declaring: &[&'static Schema] = &[
            crate::ops::types::BATCH_GET_SCHEMA_INPUT_SCHEMA,
            crate::ops::types::CREATE_CONFIGURED_TABLE_INPUT_SCHEMA,
            crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
        ];
        for (case, violation, expected) in rows {
            let stated = grouped_clause(&violation, declaring, |_| Some("[a, b]".to_owned()));
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a violation that names no list element of the shapes in hand keeps the
    /// framework's own clause — a member that is no collection, a member of a structure
    /// inside a list element, a map entry, and an element of a list no shape in hand
    /// declares.
    #[test]
    fn everything_else_keeps_its_own_clause() {
        let declaring: &[&'static Schema] = &[crate::ops::types::BATCH_GET_SCHEMA_INPUT_SCHEMA];
        let rows: [(&str, &str); 4] = [
            ("a member that is no collection", "collaborationIdentifier"),
            (
                "a member of a structure inside a list element",
                "analysisParameters.1.member.name",
            ),
            ("a map entry", "tags.team.member"),
            ("an element of a list no shape in hand declares", "ids.1.member"),
        ];
        for (case, path) in rows {
            let stated = grouped_clause(
                &broke(path, ViolationKind::MaxLength(128)),
                declaring,
                |_| Some("[a, b]".to_owned()),
            );
            assert_eq!(
                stated, None,
                "case {case:?}: expected the framework's own clause, got {stated:?}"
            );
        }
    }
}
