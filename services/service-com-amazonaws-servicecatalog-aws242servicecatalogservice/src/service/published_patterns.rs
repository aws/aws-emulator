// SPDX-License-Identifier: CC0-1.0

//! The expression a constraint clause of this service QUOTES for a `@pattern`, where the
//! expression this service publishes is not the one the model declares.
//!
//! ## The rule
//!
//! A clause about a value outside its member's `@pattern` quotes the expression the SERVICE
//! publishes for that member's shape. This service publishes three forms of one model text:
//!
//! * the model's own text, anchors and all, for almost every shape of this model;
//! * that text less the `$` that CLOSES it, for the identifier grammar
//!   ([`PUBLISHED_UNANCHORED_AT_THE_CLOSE`]): the published grammar is anchored at its start
//!   alone;
//! * that text less BOTH anchors, for the idempotency-token grammar
//!   ([`PUBLISHED_WITH_NEITHER_ANCHOR`]): the published grammar is anchored at neither end.
//!
//! Which form a shape is published with cannot be read off the text — every one of them is
//! spelled `^…$` in the model — so it is reference data about the SHAPE, kept here and keyed by
//! the expression itself. Keyed that way it holds for every member that targets the shape: in
//! any operation, in whichever of this service's two wire formats carried the value, and inside
//! the constraint set a clause nests at a collection of them.
//!
//! The DROPS themselves are the tree-wide readings of those anchors
//! ([`::service_common::validation::unanchored_at_the_close`] for the one that closes an
//! expression, [`::service_common::validation::unanchored_where_published`] for the pair), so
//! nothing about how an anchor is recognised is decided here, and the CHECK is always the
//! model's expression as written: this module changes what a refusal QUOTES and never which
//! values are refused.
//!
//! ## Where it is applied
//!
//! At both layers that word a constraint refusal of this service, through the ONE clause
//! wording below ([`constraint_clause`]): [`super::EmulatedService::override_refusal`], which
//! words every refusal the framework's own channel answers, and the per-operation collection
//! pass ([`super::submitted_collections`]), which words the refusals it restates a collection
//! or a long value inside. So a request refused for a malformed identifier ALONE and one
//! refused for that identifier beside an over-long value quote the same expression.

/// The expressions this service publishes WITHOUT the `$` that closes them, as the model
/// declares them.
///
/// One row, the identifier grammar every id-valued member of this model targets
/// (`smithy_query(query="shape",shape="Id")`: `@length` 1..100, `@pattern`
/// `^[a-zA-Z0-9_\-]*$`) — a portfolio, product, provisioning-artifact, launch-path, plan or
/// record id, in every operation that takes or reports one. The recorded refusal of a
/// malformed `CreateProvisionedProductPlan$PathId` quotes it anchored at the start alone.
///
/// Every expression not named in either table is published as the model declares it, anchors
/// and all: the tag key and tag value grammar, the provisioned-product and plan name grammars,
/// the page-token grammar and the notification-ARN grammar.
const PUBLISHED_UNANCHORED_AT_THE_CLOSE: &[&str] = &[r"^[a-zA-Z0-9_\-]*$"];

/// The expressions this service publishes with NEITHER of the anchors the model writes around
/// them, as the model declares them.
///
/// One row, the idempotency-token grammar every token-valued member of this model targets
/// (`smithy_query(query="shape",shape="IdempotencyToken")`: `@length` 1..128, `@pattern`
/// `^[a-zA-Z0-9][a-zA-Z0-9_-]*$`) — the token a provision, an update, a create or a
/// notification carries, in every operation that takes one. The recorded refusal of a
/// malformed `ProvisionProduct$ProvisionToken` quotes it with neither anchor.
const PUBLISHED_WITH_NEITHER_ANCHOR: &[&str] = &[r"^[a-zA-Z0-9][a-zA-Z0-9_-]*$"];

/// The expression a clause QUOTES for the modelled `declared`: the model's own text, or that
/// text less the anchor — or the pair of anchors — this service does not publish for the shape.
#[must_use]
pub(crate) fn published_pattern(declared: &str) -> String {
    if PUBLISHED_UNANCHORED_AT_THE_CLOSE.contains(&declared) {
        return ::service_common::validation::unanchored_at_the_close(declared);
    }
    ::service_common::validation::unanchored_where_published(declared, PUBLISHED_WITH_NEITHER_ANCHOR)
}

/// ONE violation's clause, worded the way this service words it: the framework's own sentence
/// (`Value '<v>' at '<path>' failed to satisfy constraint: <requirement>`) over the violation
/// with its `@pattern` requoted as this service publishes the expression.
///
/// The sentence is the framework's and the requoting is the tree's shared mapping
/// (`service_common::validation_message::requoted`, the same one this service's own refusal
/// seam reaches through `aws_validation_refusal_with`), so nothing of a clause is spelled here
/// and the two layers cannot word one expression differently.
#[must_use]
pub(crate) fn constraint_clause(violation: &::smithy_server_runtime::Violation) -> String {
    ::service_common::validation_message::requoted(violation, &published_pattern).message()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a clause quotes the expression this service publishes for the shape — the model's
    /// text less the closing anchor for the grammar published that way, less BOTH anchors for
    /// the grammar published that way, and the model's text as written for every other — and a
    /// drop touches no anchor the expression writes inside itself.
    ///
    /// The rows span what the rule generalises over: the published-at-the-close grammar, the
    /// grammar published with neither anchor, the grammars published as declared (a two-part
    /// one, a unicode-class one and the ARN one), and the forms a drop must decline — an
    /// expression closing with no anchor, and one closing with an escaped dollar, which is a
    /// literal and no anchor.
    #[test]
    fn a_clause_quotes_the_published_expression() {
        // (case, the model's expression, what a clause quotes)
        let rows: [(&str, &str, &str); 7] = [
            (
                "the identifier grammar, published without its closing anchor",
                r"^[a-zA-Z0-9_\-]*$",
                r"^[a-zA-Z0-9_\-]*",
            ),
            (
                "the provisioned-product name grammar, published as declared",
                r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$",
                r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$",
            ),
            (
                "the idempotency-token grammar, published without either anchor",
                r"^[a-zA-Z0-9][a-zA-Z0-9_-]*$",
                r"[a-zA-Z0-9][a-zA-Z0-9_-]*",
            ),
            (
                "the tag grammar, published as declared",
                r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
                r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
            ),
            (
                "the notification-ARN grammar, published as declared",
                r"^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$",
                r"^arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}$",
            ),
            ("an expression closing with no anchor", r"^[a-z]+", r"^[a-z]+"),
            (
                "an expression closing with an escaped dollar",
                r"^[a-z]\$",
                r"^[a-z]\$",
            ),
        ];
        for (case, declared, expected) in rows {
            let published = published_pattern(declared);
            assert_eq!(
                published, expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
        }
    }

    /// RULE: the expressions this module names are expressions the MODEL declares — a row
    /// naming text no member of this service targets would quote an expression no refusal can
    /// carry. Read off the generated input schema of an operation that takes an id-valued
    /// member, so the row cannot drift from the model.
    #[test]
    fn every_published_expression_is_one_the_model_declares() {
        let declared = ::service_common::validation_message::declared_pattern(
            crate::ops::types::CREATE_PROVISIONED_PRODUCT_PLAN_INPUT_SCHEMA,
            "pathId",
        );
        assert_eq!(
            declared,
            Some(PUBLISHED_UNANCHORED_AT_THE_CLOSE[0]),
            "expected the published row to be the expression the model declares for an \
             id-valued member, got {declared:?} against {PUBLISHED_UNANCHORED_AT_THE_CLOSE:?}"
        );
        let token = ::service_common::validation_message::declared_pattern(
            crate::ops::types::PROVISION_PRODUCT_INPUT_SCHEMA,
            "provisionToken",
        );
        assert_eq!(
            token,
            Some(PUBLISHED_WITH_NEITHER_ANCHOR[0]),
            "expected the published row to be the expression the model declares for a \
             token-valued member, got {token:?} against {PUBLISHED_WITH_NEITHER_ANCHOR:?}"
        );
    }
}
