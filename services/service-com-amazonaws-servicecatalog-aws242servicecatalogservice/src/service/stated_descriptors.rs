// SPDX-License-Identifier: CC0-1.0

//! The constraint DESCRIPTOR a clause of this service states: the value set an enumerated
//! member's clause lists, the order it lists it in, and the member path the clause is stated
//! at.
//!
//! ## The rule
//!
//! A constraint clause of this service is the framework's own sentence — `Value '<the
//! submitted value>' at '<member path>' failed to satisfy constraint: <requirement>` — and
//! the descriptor its requirement ends in is a property of the MEMBER rather than of the
//! request. Two of those descriptors are not the ones the framework's constraint walk
//! writes:
//!
//! * the VALUE SET an enumerated member's clause lists is listed in the order the layer in
//!   front of this service walks its own table of the admissible values, which is neither the
//!   order the model declares them in nor a sort of them
//!   ([`::service_common::validation_message::in_hashed_enum_order`]: ascending bucket over
//!   each value's string hash). The order is computed from the declared values themselves, so
//!   it belongs to the enumerated TYPE — every member targeting one enum is listed alike, in
//!   any operation, and a type the model gains needs no row anywhere.
//! * the MEMBER PATH a clause is stated at is the lowerCamel input member the value arrived
//!   on for almost every clause of this service, and the name the service validates the value
//!   under for the one clause its own request model names differently
//!   ([`PUBLISHED_MEMBER_PATHS`]): the self-service-action execution read resolves its
//!   parameters for an ENTITY named by the provisioned product the request addresses, and an
//!   id of no length at all names no entity, so the FLOOR that id is held to is stated at the
//!   entity's own id. The same member's `@length` ceiling and its character grammar are
//!   refusals of the request member itself and are stated there, as the recorded refusal of
//!   each shows. Which clauses those are cannot be read off the model, which declares only the
//!   wire member, so it is reference data about the OPERATION's member and the CLASS of
//!   clause.
//!
//! Neither changes which values are refused, which error code they are refused under or which
//! status the refusal carries: this module states the descriptor a refusal PRINTS.
//!
//! ## Where it is applied
//!
//! Through the ONE refusal wording below ([`refusal`]), which both layers that word a
//! constraint refusal of this service reach: [`super::EmulatedService::override_refusal`],
//! which words every refusal the framework's own channel answers, and the per-operation
//! collection pass ([`super::submitted_collections`]), whose clause wording is
//! [`constraint_clause`]. The member path of the one operation whose clauses the framework's
//! own channel cannot place — that seam is handed the violations alone and never the
//! operation they were read for — is stated in FRONT of that operation instead
//! ([`execution_parameters_refusal`], wired in [`super::submitted_collections`]).

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::Schema;
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::{
    aws_validation_refusal_with, in_hashed_enum_order, quoting_an_empty_submitted_collection,
    quoting_the_whole_submitted_value,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The member paths this service states a clause at that are NOT the input member the value
/// arrived on, as `(the operation, the walk's member path, the path a clause states it at)`.
///
/// One row. `DescribeServiceActionExecutionParameters` "finds the default parameters for a
/// specific self-service action on a specific provisioned product"
/// (`smithy_query(query="operation",operation="DescribeServiceActionExecutionParameters")`),
/// and its `ProvisionedProductId` — modelled `Id`, required — names the ENTITY those
/// parameters are resolved for: an id of no length at all names no entity, and the recorded
/// refusal of an EMPTY `ProvisionedProductId` on that operation states the clause at
/// `entityId`. Only the `@length` FLOOR moves ([`moved_by_class`]): the recorded refusal of an
/// over-long id on the same operation, and of one outside the identifier grammar, each state
/// the clause at the request member, which is where every other operation taking a provisioned
/// product's id states every clause about it.
const PUBLISHED_MEMBER_PATHS: &[(&str, &str, &str)] = &[(
    "DescribeServiceActionExecutionParameters",
    "provisionedProductId",
    "entityId",
)];

/// Whether a clause of `kind` is one [`PUBLISHED_MEMBER_PATHS`] moves: the `@length` FLOOR a
/// value fell under, and no other class.
///
/// What the entity's id carries is a LENGTH it must reach, so a value outside the member's
/// own ceiling or its character grammar is a refusal of the request member and keeps the
/// walk's own path.
fn moved_by_class(kind: &ViolationKind) -> bool {
    matches!(kind, ViolationKind::MinLength(_))
}

/// The member path a clause of `operation` is stated at for a violation the framework's walk
/// reports at `path`, and `None` wherever the two agree — which is every other operation,
/// every other member and every other class of clause.
fn published_member_path(
    operation: &str,
    path: &str,
    kind: &ViolationKind,
) -> Option<&'static str> {
    if !moved_by_class(kind) {
        return None;
    }
    PUBLISHED_MEMBER_PATHS
        .iter()
        .find(|(served, walked, _)| *served == operation && *walked == path)
        .map(|(_, _, stated)| *stated)
}

/// `violation` at the member path `operation` states it at ([`published_member_path`]), and
/// untouched where that is the path the walk already reported.
fn at_the_published_member_path(operation: &str, violation: Violation) -> Violation {
    match published_member_path(operation, &violation.path, &violation.kind) {
        Some(path) => Violation {
            path: path.to_string(),
            ..violation
        },
        None => violation,
    }
}

/// `violation` with the descriptors this service states restated on it: an enumerated
/// member's value set in the order this service lists it, and an empty COLLECTION quoted as
/// the request carried it rather than as the walk's own size summary.
///
/// Restated on the VIOLATION rather than in a rendered message, so the clause, the member path
/// and the echoed value keep coming from the one layer that writes them.
fn stated(violation: Violation) -> Violation {
    in_hashed_enum_order(&quoting_an_empty_submitted_collection(violation))
}

/// ONE violation's clause, worded the way this service words it: the framework's sentence over
/// the violation with the descriptors above restated and its `@pattern` requoted as this
/// service publishes the expression ([`super::published_patterns`]).
///
/// The [`::service_common::submitted_collections::ClauseWording`] of this service's collection
/// pass, so a clause that pass restates and a clause the framework's own channel words state
/// one descriptor.
#[must_use]
pub(crate) fn constraint_clause(violation: &Violation) -> String {
    super::published_patterns::constraint_clause(&stated(violation.clone()))
}

/// The refusal `violations` earn: the framework's envelope over the framework's clauses, with
/// every descriptor this service states restated first.
///
/// The ONE wording of a constraint refusal of this service, so the error code, the envelope,
/// the clause count and every descriptor are the same whichever layer answered.
#[must_use]
pub(crate) fn refusal(violations: Vec<Violation>) -> Option<Refused> {
    let stated = violations.into_iter().map(stated).collect();
    aws_validation_refusal_with(
        &Refusal::Invalid(stated),
        super::published_patterns::published_pattern,
    )
}

/// How the self-service-action execution read words a refusal of its own request body: the one
/// wording above, over violations whose member path is the one this service states
/// ([`PUBLISHED_MEMBER_PATHS`]) and whose value is the one the request carried.
///
/// A [`::service_common::front_door::BodyReport`], because the seam that words every other
/// refusal of this service is handed the violations ALONE: nothing there says which
/// operation's input they were read from, and this member's path is a fact of the operation.
/// The request and the input schema it is handed beside them decide nothing here — the member
/// path is the walk's own spelling and the echo travels with each violation — so the whole
/// refusal is the one [`refusal`] words.
#[must_use]
pub(crate) fn execution_parameters_refusal(
    refused: &[(Violation, SubmittedEcho)],
    _req: &RtRequest,
    _input_schema: &'static Schema,
) -> Option<Refused> {
    let stated = refused
        .iter()
        .map(|(violation, echo)| {
            at_the_published_member_path(
                EXECUTION_PARAMETERS_OPERATION,
                // Every clause quotes the value the member held however long it was: the
                // walk's own elision marker is text no service emits, which is the same
                // reading the collection pass applies to every other operation.
                quoting_the_whole_submitted_value(violation.clone(), echo),
            )
        })
        .collect();
    refusal(stated)
}

/// The operation [`execution_parameters_refusal`] words, named once so the wording and the row
/// it reads cannot name two different operations.
const EXECUTION_PARAMETERS_OPERATION: &str = PUBLISHED_MEMBER_PATHS[0].0;

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of an enumerated member, as the framework's walk reports one.
    fn outside_the_set(path: &str, value: &str, declared: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(declared.iter().map(|v| (*v).to_string()).collect()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: an enumerated member's clause lists the value set in the order this service lists
    /// it, which is neither the model's declaration order nor a sort, and lists every value the
    /// model declares exactly once.
    ///
    /// The rows are the two value sets whose listing is recorded — the access-level filter key
    /// and the stack-set operation type, whose orders differ from each other's AND from their
    /// declaration order, so no single sort produces both — and one the recordings do not
    /// cover, which is held to the part of the rule that holds for every set: the listing is a
    /// permutation of the declared values.
    #[test]
    fn a_value_set_is_listed_in_the_order_this_service_lists_it() {
        // (case, the values the model declares, the order a clause lists them in)
        let recorded: [(&str, &[&str], &[&str]); 2] = [
            (
                "the access-level filter key",
                &["Account", "Role", "User"],
                &["User", "Account", "Role"],
            ),
            (
                "the stack-set operation type",
                &["CREATE", "UPDATE", "DELETE"],
                &["UPDATE", "DELETE", "CREATE"],
            ),
        ];
        for (case, declared, expected) in recorded {
            let listed = listed_values(&stated(outside_the_set("member", "nope", declared)));
            assert_eq!(
                listed, expected,
                "case {case:?}: expected {expected:?}, got {listed:?}"
            );
        }
        // `smithy_query(query="shape",shape="PortfolioShareType")`, a set no recording of this
        // service lists: every value the model declares is listed exactly once.
        let declared = ["IMPORTED", "AWS_SERVICECATALOG", "AWS_ORGANIZATIONS"];
        let mut listed = listed_values(&stated(outside_the_set("member", "nope", &declared)));
        listed.sort_unstable();
        let mut expected: Vec<String> = declared.iter().map(|v| (*v).to_string()).collect();
        expected.sort_unstable();
        assert_eq!(
            listed, expected,
            "case \"the portfolio share type\": expected the declared values listed once each, \
             got {listed:?}"
        );
    }

    /// The values a violation's own value set holds, in the order it holds them.
    fn listed_values(violation: &Violation) -> Vec<String> {
        match &violation.kind {
            ViolationKind::EnumValue(values) => values.clone(),
            other => panic!("expected an enumerated member's violation, got {other:?}"),
        }
    }

    /// RULE: a clause is stated at the member path this service states it at — the walk's own
    /// member for almost every clause, and the name the service validates the value under for
    /// the one clause it names differently.
    ///
    /// The rows span what the rule generalises over: the moved clause, the CLASSES of clause
    /// about the same member that do not move (its `@length` ceiling and its character
    /// grammar), the SAME member name on another operation, another member of the restating
    /// operation, and a nested path.
    #[test]
    fn a_clause_is_stated_at_the_published_member_path() {
        // (case, the operation, the class, the walk's path, the path a clause is stated at)
        let rows: [(&str, &str, ViolationKind, &str, &str); 6] = [
            (
                "the floor the entity an execution's parameters are resolved for is held to",
                "DescribeServiceActionExecutionParameters",
                ViolationKind::MinLength(1),
                "provisionedProductId",
                "entityId",
            ),
            (
                "the same member's own ceiling, a refusal of the request member",
                "DescribeServiceActionExecutionParameters",
                ViolationKind::MaxLength(100),
                "provisionedProductId",
                "provisionedProductId",
            ),
            (
                "the same member's character grammar, a refusal of the request member",
                "DescribeServiceActionExecutionParameters",
                ViolationKind::Pattern(r"^[a-zA-Z0-9_\-]*$".to_string()),
                "provisionedProductId",
                "provisionedProductId",
            ),
            (
                "the same member name and class on another operation",
                "TerminateProvisionedProduct",
                ViolationKind::MinLength(1),
                "provisionedProductId",
                "provisionedProductId",
            ),
            (
                "another member of the restating operation",
                "DescribeServiceActionExecutionParameters",
                ViolationKind::MinLength(1),
                "serviceActionId",
                "serviceActionId",
            ),
            (
                "a nested path of the restating operation",
                "DescribeServiceActionExecutionParameters",
                ViolationKind::MinLength(1),
                "provisioningParameters.1.member.value",
                "provisioningParameters.1.member.value",
            ),
        ];
        for (case, operation, kind, walked, expected) in rows {
            let violation = Violation {
                path: walked.to_string(),
                kind,
                value: Some(String::new()),
                sensitive: false,
            };
            let stated = at_the_published_member_path(operation, violation);
            assert_eq!(
                stated.path, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.path
            );
        }
    }
}
