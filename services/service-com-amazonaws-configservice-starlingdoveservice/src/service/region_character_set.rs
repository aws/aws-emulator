// SPDX-License-Identifier: CC0-1.0

//! The character class the wire holds a value naming an AWS REGION to, which this model
//! declares no expression for.
//!
//! A member carrying ONE region is bounded by the shape the model carries it in
//! (`smithy_query(query="shape", shape="AwsRegion")` gives `@length(1, 64)` and no
//! `@pattern` at all), while the validator in front of this service also holds such a value
//! to the characters a region name is written with: lowercase letters, digits and hyphens,
//! accounted for END TO END. So a value at such a member can break TWO requirements at once
//! — the length the model declares and the class the wire applies — and a refusal states one
//! clause for each, which is what this module supplies
//! ([`implied_expression`]).
//!
//! The class belongs to the SHAPE rather than to one operation, so it holds wherever a member
//! targeting that shape travels: the region a resource is aggregated from, the region an
//! aggregation is authorized for, and the region a listing or a count is filtered by alike
//! ([`REGION_MEMBERS`]).
//!
//! Only the CLAUSE is this module's: the class is stated beside the requirements the walk
//! itself found, so a value the walk admitted is admitted here too and no request is refused
//! for this class alone.

use aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};

/// The expression the wire ADVERTISES for a region name: the characters a region is written
/// with, as the class itself. It is fixed text of the clause rather than anything derived
/// from a request.
const REGION_EXPRESSION: &str = "[a-z0-9-]+";

/// The step the validating walk pushes for a collection's element
/// (`<member>.<index>.member`), which is not a member name.
const COLLECTION_STEP: &str = "member";

/// The members of this model that carry ONE AWS region, as the shape that DECLARES each and
/// the member's own declared name — the operation inputs that take a region directly and the
/// structures a request nests one in.
///
/// Read off the model rather than spelled as a list of names alone, so the inline test below
/// can hold every row to the model's own schema: each listed member targets the region shape,
/// whose `@length(1, 64)` the test checks. A member this list does not hold keeps the
/// requirements the walk found and nothing more, which is the fail-safe direction.
static REGION_MEMBERS: &[(&::aws_smithy_schema::Schema, &str)] = &[
    (
        crate::ops::types::DELETE_AGGREGATION_AUTHORIZATION_INPUT_SCHEMA,
        "AuthorizedAwsRegion",
    ),
    (
        crate::ops::types::DELETE_PENDING_AGGREGATION_REQUEST_INPUT_SCHEMA,
        "RequesterAwsRegion",
    ),
    (
        crate::ops::types::GET_AGGREGATE_COMPLIANCE_DETAILS_BY_CONFIG_RULE_INPUT_SCHEMA,
        "AwsRegion",
    ),
    (
        crate::ops::types::PUT_AGGREGATION_AUTHORIZATION_INPUT_SCHEMA,
        "AuthorizedAwsRegion",
    ),
    (
        &crate::ops::types::AggregateConformancePackComplianceFilters::SCHEMA,
        "AwsRegion",
    ),
    (
        &crate::ops::types::AggregateConformancePackComplianceSummaryFilters::SCHEMA,
        "AwsRegion",
    ),
    (
        &crate::ops::types::AggregateResourceIdentifier::SCHEMA,
        "SourceRegion",
    ),
    (
        &crate::ops::types::ConfigRuleComplianceFilters::SCHEMA,
        "AwsRegion",
    ),
    (
        &crate::ops::types::ConfigRuleComplianceSummaryFilters::SCHEMA,
        "AwsRegion",
    ),
    (&crate::ops::types::ResourceCountFilters::SCHEMA, "Region"),
    (&crate::ops::types::ResourceFilters::SCHEMA, "Region"),
];

/// Whether `violation_path` ends at a member carrying ONE AWS region.
///
/// Keyed on the member the path ENDS at, so the class holds wherever that member travels —
/// directly on an input, and inside a structure a request nests. Every member of this model
/// bearing one of those names targets the region shape, which the inline test below holds to
/// the model.
fn carries_one_region(violation_path: &str) -> bool {
    let member = violation_path
        .rsplit_once('.')
        .map_or(violation_path, |(_, member)| member);
    REGION_MEMBERS
        .iter()
        .any(|(_, declared)| path::member(declared) == member)
}

/// Whether `value` is written the way a region name is: lowercase letters, digits and
/// hyphens, and at least one character — the whole value, because the class the wire applies
/// accounts for the value end to end rather than being found somewhere in it.
///
/// A pass over the value rather than a match, so a caller's value buys a linear read.
fn is_written_as_a_region(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The class a value at a region member broke, as a violation of its own, or `None` when the
/// member is not a region's or its value is written the way a region name is.
///
/// A violation at a position INSIDE a collection is left alone, for the reason the implied
/// length of an account id leaves one alone: this service states a collection's element
/// constraints against the COLLECTION, as the whole set the element shape declares, which a
/// per-element clause cannot be rebuilt into.
pub(super) fn implied_expression(violation: &Violation) -> Option<Violation> {
    let value = violation.value.as_deref()?;
    if !carries_one_region(&violation.path)
        || violation
            .path
            .split('.')
            .any(|segment| segment == COLLECTION_STEP)
        || is_written_as_a_region(value)
    {
        return None;
    }
    Some(Violation {
        path: violation.path.clone(),
        kind: ViolationKind::Pattern(REGION_EXPRESSION.to_string()),
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_schema_server::constraints::LengthTrait;

    /// Every row of [`REGION_MEMBERS`] names a member its shape really declares, carrying the
    /// bounds the region shape declares — so a member renamed or retargeted upstream cannot
    /// silently take the class with it.
    #[test]
    fn every_listed_member_is_a_region_member_of_this_model() {
        for (shape, member_name) in REGION_MEMBERS {
            let shape_name = shape.shape_id().shape_name();
            let declared = shape
                .members()
                .iter()
                .copied()
                .find(|member| member.member_name() == Some(*member_name))
                .unwrap_or_else(|| {
                    panic!("case {member_name:?} of {shape_name:?}: the shape must declare it")
                });
            let length = declared
                .traits()
                .and_then(|traits| traits.get(&LengthTrait::TRAIT_ID))
                .and_then(|trait_| trait_.as_any().downcast_ref::<LengthTrait>())
                .unwrap_or_else(|| {
                    panic!("case {member_name:?} of {shape_name:?}: expected a length bound")
                });
            assert_eq!(
                (length.min, length.max),
                (Some(1), Some(64)),
                "case {member_name:?} of {shape_name:?}: expected the region shape's bounds, \
                 got {length:?}"
            );
        }
    }

    /// RULE: a value at a region member that is not written the way a region name is breaks
    /// the class the wire applies, whatever the requirement the walk itself found.
    ///
    /// The rows differ along what the rule generalises over: which member the region sits at
    /// and how deep in the request, what is wrong with the value (empty, upper case, a
    /// character outside the class, padding), and a well-formed region at the same member.
    #[test]
    fn a_value_outside_the_class_is_stated_as_its_own_clause() {
        let rows: [(&str, &str, &str, bool); 9] = [
            ("an empty source region", "resourceIdentifier.sourceRegion", "", true),
            (
                "an upper-case source region",
                "resourceIdentifier.sourceRegion",
                "US-WEST-2",
                true,
            ),
            (
                "a source region carrying an underscore",
                "resourceIdentifier.sourceRegion",
                "us_west_2",
                true,
            ),
            (
                "a padded source region",
                "resourceIdentifier.sourceRegion",
                " us-west-2",
                true,
            ),
            ("an empty authorized region", "authorizedAwsRegion", "", true),
            ("an empty filter region", "filters.region", "", true),
            (
                "a well-formed source region",
                "resourceIdentifier.sourceRegion",
                "us-west-2",
                false,
            ),
            (
                "a well-formed region at a top-level member",
                "awsRegion",
                "eu-central-1",
                false,
            ),
            ("a value at another member", "configRuleName", "NOT a region", false),
        ];

        for (case, at, value, expected) in rows {
            let found = Violation {
                path: at.to_string(),
                kind: ViolationKind::MinLength(1),
                value: Some(value.to_string()),
                sensitive: false,
            };
            let implied = implied_expression(&found);
            assert_eq!(
                implied.is_some(),
                expected,
                "case {case:?}: expected an implied expression == {expected}, got {implied:?}"
            );
            if let Some(implied) = implied {
                assert_eq!(
                    implied.kind,
                    ViolationKind::Pattern(REGION_EXPRESSION.to_string()),
                    "case {case:?}: expected the class the wire applies"
                );
                assert_eq!(
                    (implied.path.as_str(), implied.value.as_deref()),
                    (at, Some(value)),
                    "case {case:?}: expected the member and the submitted value kept"
                );
            }
        }
    }

    /// An element of a collection keeps the clause the walk stated: a collection's element
    /// constraints are stated against the collection, as the whole set its elements satisfy.
    #[test]
    fn an_element_of_a_collection_is_left_to_the_element_set() {
        let found = Violation {
            path: "resourceIdentifiers.1.member.sourceRegion".to_string(),
            kind: ViolationKind::MinLength(1),
            value: Some(String::new()),
            sensitive: false,
        };
        let implied = implied_expression(&found);
        assert!(
            implied.is_none(),
            "case \"a region inside a collection\": expected no implied clause, got {implied:?}"
        );
    }

    /// A violation carrying NO value — an absent member — is about the shape of the request
    /// rather than about a value, so no class is stated for it.
    #[test]
    fn an_absent_region_states_no_class() {
        let found = Violation {
            path: "authorizedAwsRegion".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let implied = implied_expression(&found);
        assert!(
            implied.is_none(),
            "case \"an absent region\": expected no implied clause, got {implied:?}"
        );
    }
}
