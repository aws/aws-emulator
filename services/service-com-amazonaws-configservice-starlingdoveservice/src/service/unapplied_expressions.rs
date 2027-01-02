// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern`s this model DECLARES that the framework's constraint walk cannot
//! APPLY, applied — so a member's clause set states every expression the model declares for
//! it.
//!
//! The framework's walk compiles a `@pattern` with an engine that treats an expression it
//! cannot compile as SATISFIED, so a member whose expression that engine will not read is
//! admitted whatever it holds: the requirement the model publishes for it reaches no request,
//! and a value that breaks it AND a bound of the same member is refused naming the bound
//! alone. The gap, and the one statement of it for this tree, is
//! [`::service_common::unapplied_patterns`]: the check is the MODEL's own expression text,
//! evaluated by a look-around-capable engine under an explicit step budget, at every position
//! of the built request — so no member and no expression is named here.
//!
//! Where the recovered clause is STATED is this service's own choice, and it is taken from the
//! validator that refused the request:
//!
//! * a member Config's own request validation names ([`super::SERVICE_VALIDATED_INPUTS`])
//!   states its `@pattern` requirement BEFORE the bound requirement of the same member;
//! * every other member keeps the order the clauses were collected in — the bounds the walk
//!   checks before an expression, and then the expression that walk could not apply.
//!
//! Both orders place the MEMBERS identically, in the order the operation's input shape
//! declares them, and neither changes a clause's wording: the sentence, the member path and
//! the value each clause quotes are the ones [`super::constraint_envelope`] words for every
//! other violation.

use aws_smithy_runtime_api::http::Request as RtRequest;
use smithy_server_runtime::{Operation, ServerHttpProtocol, Violation};

/// The violations of one request as ONE refusal states them: the ones the framework's
/// collecting walk reported, and the ones whose expression that walk could not apply.
///
/// `walked` is handed back untouched for a request that breaks no such expression, which is
/// every request of an operation whose input declares none — so nothing about the refusals
/// this service already words changes.
///
/// Generic in the operation only because the READ of its input is: everything else is the
/// shared crate's own non-generic walk, so a copy of this body per operation is a stack frame
/// and no work at all.
pub(super) fn stated_with_the_expressions_the_walk_cannot_apply<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    walked: Vec<Violation>,
) -> Vec<Violation> {
    stated_together(
        Op::INPUT_SCHEMA,
        walked,
        ::service_common::unapplied_patterns::unapplied_violations_everywhere::<Op>(protocol, req),
    )
}

/// The merge itself, which is about the INPUT SHAPE and not about the operation's type: one
/// compiled body for the whole service rather than one per operation
/// ([`stated_with_the_expressions_the_walk_cannot_apply`] is generic only in the read of its
/// input).
fn stated_together(
    input_schema: &'static ::aws_smithy_schema::Schema,
    walked: Vec<Violation>,
    recovered: Vec<Violation>,
) -> Vec<Violation> {
    if recovered.is_empty() {
        return walked;
    }
    match super::is_service_validated(input_schema) {
        true => ::service_common::unapplied_patterns::stated_together(
            input_schema,
            walked,
            recovered,
        ),
        false => ::service_common::unapplied_patterns::stated_together_keeping_clause_order(
            input_schema,
            walked,
            recovered,
        ),
    }
}
