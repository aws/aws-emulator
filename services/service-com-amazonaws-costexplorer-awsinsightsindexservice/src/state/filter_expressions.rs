// SPDX-License-Identifier: CC0-1.0

//! The query rule a `Filter` expression is held to.
//!
//! A filter SELECTS cost and usage; it does not name resources this account holds. Cost
//! Explorer therefore judges a filter by its own rule over a selector's `Key` and `Values`
//! TOGETHER — the combination the two members' documentation states the service refuses —
//! rather than by the constraints the shapes behind those members declare: a key that
//! matches nothing selects no cost, which is a zero-amount result and not a refusal ("A key
//! that doesn't exist doesn't return an error: `EQUALS` matches no costs",
//! `smithy_query(query="doc", shape="ProductAttributeValues", member="Key")`).
//!
//! It lives here rather than in one handler because every read that takes a `Filter` takes
//! the same `Expression` (`smithy_query(query="digest")` — the cost and usage reports, the
//! cost category, dimension value and tag reads, the forecasts and the reservation and
//! savings plans reports), so two of them handed the same filter must not answer
//! differently.

use crate::ops::types::{CostCategoryValues, Expression, TagValues};

/// What Cost Explorer answers a filter whose `selector` carries an empty key beside values.
///
/// RECORDED wording. `selector` is the member of `Expression` the filter selected on, named
/// as the MODEL names it, and the rest of the sentence is fixed text: it echoes neither the
/// values the request carried nor the operation it was addressed to, so every such filter
/// earns the same sentence for the same selector.
///
/// The rule is the two members' own: a `Key` is matched against the values beside it, so a
/// key naming nothing can be accompanied by no values — "unless `MatchOptions` includes
/// `ABSENT`, you must specify both `Key` and `Values`, or the request fails with a
/// `ValidationException`" (`smithy_query(query="doc", shape="CostCategoryValues")`).
pub fn empty_filter_key_refusal(selector: &str) -> String {
    format!("When {selector} expression's key is empty string, values should be empty too")
}

/// The `Expression` selectors this rule is read over, named as the model names them
/// (`smithy_query(query="shape", shape="Expression")`).
///
/// The two selectors whose `Key` is free text the CALLER writes — a cost category's name and
/// a tag's key — which is what makes an EMPTY one possible at all. `Dimensions` keys an
/// enumerated type, so a key with no characters is outside that set and refused as such
/// (`crate::service::dimension_keys`), and `ProductAttributes` documents a different rule
/// for its own pair ("To match costs that have no value for the key, set `MatchOptions` to
/// `ABSENT` and omit `Values`. Otherwise, `Values` is required.").
pub const FILTER_SELECTORS: &[&str] = &[COST_CATEGORIES_SELECTOR, TAGS_SELECTOR];

/// The `Expression` member that selects on cost categories.
const COST_CATEGORIES_SELECTOR: &str = "CostCategories";

/// The `Expression` member that selects on cost allocation tags.
const TAGS_SELECTOR: &str = "Tags";

/// How deep a filter `Expression` may nest before this service stops reading it.
///
/// The model documents no depth, so the bound is CHOSEN — the same bound and the same
/// reason as the threshold expression's
/// ([`crate::state::MAX_THRESHOLD_EXPRESSION_DEPTH`]): it stops caller-supplied nesting from
/// costing this process a stack frame per level, and it is far past the nesting any filter
/// needs. A filter nested deeper is read no further rather than refused: the depth is this
/// reading's bound, not a rule of the service.
pub const MAX_FILTER_EXPRESSION_DEPTH: usize = 10;

/// Check `filter` against Cost Explorer's query rule, returning the refusal text for a
/// filter that breaks it.
///
/// Read over the WHOLE expression: an `Expression` nests through `And`, `Or` and `Not`, so a
/// selector sits at any depth and each one is judged where it sits.
pub fn validate_filter_expression(filter: &Expression) -> Result<(), String> {
    validate_at(filter, 0)
}

/// Check one level of an expression, then the branches below it.
fn validate_at(expression: &Expression, depth: usize) -> Result<(), String> {
    if depth > MAX_FILTER_EXPRESSION_DEPTH {
        return Ok(());
    }
    for (selector, key, values) in [
        (
            COST_CATEGORIES_SELECTOR,
            expression
                .cost_categories
                .as_ref()
                .and_then(|selected: &CostCategoryValues| selected.key.as_deref()),
            expression
                .cost_categories
                .as_ref()
                .and_then(|selected| selected.values.as_deref()),
        ),
        (
            TAGS_SELECTOR,
            expression
                .tags
                .as_ref()
                .and_then(|selected: &TagValues| selected.key.as_deref()),
            expression
                .tags
                .as_ref()
                .and_then(|selected| selected.values.as_deref()),
        ),
    ] {
        // The rule is about the PAIR: a key with no characters names nothing for a value to
        // be matched against, so values beside it are what the filter cannot hold. A key
        // with no values, and values with no key at all, are each left alone here.
        if key == Some("") && values.is_some_and(|values| !values.is_empty()) {
            return Err(empty_filter_key_refusal(selector));
        }
    }
    for branch in expression
        .and
        .iter()
        .flatten()
        .chain(expression.or.iter().flatten())
    {
        validate_at(branch, depth + 1)?;
    }
    match expression.not.as_deref() {
        Some(negated) => validate_at(negated, depth + 1),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `CostCategories` selector on `key` with `values`.
    fn cost_categories(key: Option<&str>, values: Option<&[&str]>) -> Expression {
        Expression {
            cost_categories: Some(CostCategoryValues {
                key: key.map(str::to_string),
                values: values.map(|values| values.iter().map(|v| (*v).to_string()).collect()),
                match_options: None,
            }),
            ..Expression::default()
        }
    }

    /// A `Tags` selector on `key` with `values`.
    fn tags(key: Option<&str>, values: Option<&[&str]>) -> Expression {
        Expression {
            tags: Some(TagValues {
                key: key.map(str::to_string),
                values: values.map(|values| values.iter().map(|v| (*v).to_string()).collect()),
                match_options: None,
            }),
            ..Expression::default()
        }
    }

    /// `expression` nested one `And` step down.
    fn under_and(expression: Expression) -> Expression {
        Expression {
            and: Some(vec![expression]),
            ..Expression::default()
        }
    }

    /// `expression` nested one `Not` step down.
    fn under_not(expression: Expression) -> Expression {
        Expression {
            not: Some(Box::new(expression)),
            ..Expression::default()
        }
    }

    /// RULE: a selector whose key has no characters and whose value list is not empty is
    /// refused in the service's own words, naming that selector — wherever in the expression
    /// it sits.
    ///
    /// The table spans what the rule generalises over: each selector whose key is free text,
    /// the number of values beside the empty key, and the depth the selector sits at.
    #[test]
    fn an_empty_key_beside_values_is_refused_naming_its_selector() {
        let cases = [
            (
                "a cost category selector",
                cost_categories(Some(""), Some(&["finance"])),
                "CostCategories",
            ),
            (
                "a cost category selector with several values",
                cost_categories(Some(""), Some(&["finance", "ops"])),
                "CostCategories",
            ),
            ("a tag selector", tags(Some(""), Some(&["team"])), "Tags"),
            (
                "a selector under an And",
                under_and(cost_categories(Some(""), Some(&["finance"]))),
                "CostCategories",
            ),
            (
                "a selector under a Not",
                under_not(tags(Some(""), Some(&["team"]))),
                "Tags",
            ),
            (
                "a selector two steps down",
                under_and(under_not(cost_categories(Some(""), Some(&["finance"])))),
                "CostCategories",
            ),
        ];
        for (case, filter, selector) in cases {
            let refused = validate_filter_expression(&filter);
            assert_eq!(
                refused,
                Err(empty_filter_key_refusal(selector)),
                "case {case:?}: expected the empty-key refusal for {selector}, got {refused:?}"
            );
        }
    }

    /// RULE: every other filter is admitted — the key's own length and characters are no
    /// part of this rule, and neither is a key with no values beside it.
    ///
    /// The rows span the other direction of each half of the rule: a key no cost category
    /// matches, one past the length the cost category NAME shape bounds, an empty key with
    /// no values and with an empty list, values with no key, and an expression carrying no
    /// selector at all.
    #[test]
    fn every_other_filter_is_admitted() {
        let long_key = "k".repeat(200);
        let cases = [
            (
                "a key nothing matches",
                cost_categories(Some("no-such-cost-category"), Some(&["finance"])),
            ),
            (
                "a key past the length the name shape bounds",
                cost_categories(Some(long_key.as_str()), Some(&["finance"])),
            ),
            ("an empty key with no values", cost_categories(Some(""), None)),
            (
                "an empty key with an empty value list",
                cost_categories(Some(""), Some(&[])),
            ),
            ("values with no key", cost_categories(None, Some(&["finance"]))),
            ("an empty tag key with no values", tags(Some(""), None)),
            ("no selector at all", Expression::default()),
            (
                "an admitted selector under an And",
                under_and(tags(Some("team"), Some(&["finance"]))),
            ),
        ];
        for (case, filter) in cases {
            let refused = validate_filter_expression(&filter);
            assert_eq!(
                refused,
                Ok(()),
                "case {case:?}: expected the filter admitted, got {refused:?}"
            );
        }
    }

    /// RULE: reading a filter costs a bounded number of levels however deeply the request
    /// nested it, and a filter nested past that bound is still answered rather than failing
    /// the process.
    #[test]
    fn a_filter_nested_past_the_bound_is_read_no_further() {
        let mut filter = cost_categories(Some(""), Some(&["finance"]));
        for _ in 0..MAX_FILTER_EXPRESSION_DEPTH * 4 {
            filter = under_and(filter);
        }
        assert_eq!(
            validate_filter_expression(&filter),
            Ok(()),
            "case \"nested past the bound\": expected the reading to stop at the bound"
        );
    }
}
