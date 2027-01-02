// SPDX-License-Identifier: CC0-1.0

//! The ORDER one constraint refusal states the clauses about ONE member in, which this front
//! door states the same way for every member it carries.
//!
//! One value can break two requirements of the member carrying it at once — a `@length` bound
//! and the `@pattern` beside it — and the refusal then carries a clause about each, joined in
//! one counted envelope ([`super`] owns the words, this module owns only their order). This
//! front door states the BOUNDS on the value's length ahead of the expression that value had
//! to match, whichever of the member's two bounds it broke: the audit report's identifier past
//! the ceiling of its `@length 36..36`
//! (`smithy_query(query="shape",shape="com.amazonaws.acmpca#AuditReportId")`) is stated as too
//! long and then as outside the expression, and a CA ARN under its floor
//! (`certificateAuthorityArn`) or a subject attribute's `country` at either edge of its own
//! bound is stated the same way — the length of a value is the measure the expression is then
//! read over, so it leads. So the order is the same for every member, at any depth of any
//! request, and a member the model gains is stated like the rest without anything being added
//! here.
//!
//! WHICH recordings decided it: the refusals of this front door's audit-report read for an
//! identifier at either edge of that `@length` bound, every one of which states the bound and
//! then the expression. One earlier recording of the same read states them the other way
//! round, and the order here follows the refusals of the report identifier's own bounds
//! rather than that one — so a future reading of this order is a question about which
//! recordings it is held to, not about the wording, which is [`super`]'s either way.
//!
//! What is NOT decided here: the clauses themselves, their member paths and their
//! requirements, which stay exactly as the framework's walk collected them and [`super`]
//! restates them; the MEMBERS of one message, which stay in the order the walk found them;
//! and the order itself, which is the fleet's own
//! (`service_common::validation_message::in_length_bounds_first_order`), so this module is a
//! GATE on that order rather than a second copy of it.

use smithy_server_runtime::Violation;

/// `violations` in the order one refusal of this front door states them: within one member
/// the bounds on the value's length first, the expression it had to match behind them and
/// every other requirement behind that, and each member where the walk first reported it.
///
/// The order is not written here — it is the fleet's own
/// (`service_common::validation_message::in_length_bounds_first_order`), applied to the WHOLE
/// refusal. The walk hands over at most its own ceiling of violations
/// (`service_common::validation::MAX_VIOLATIONS`), so the work is bounded by the framework
/// rather than by one request.
#[must_use]
pub(super) fn in_stated_clause_order(violations: &[Violation]) -> Vec<&Violation> {
    ::service_common::validation_message::in_length_bounds_first_order(violations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// A violation of the length FLOOR of `path`.
    fn floor(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MinLength(36),
            value: None,
            sensitive: false,
        }
    }

    /// A violation of the length CEILING of `path`.
    fn ceiling(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(36),
            value: None,
            sensitive: false,
        }
    }

    /// A violation of the value RANGE of `path`, a third constraint class, which is stated
    /// behind the expression.
    fn range(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxValue("1000".to_string()),
            value: None,
            sensitive: false,
        }
    }

    /// A violation of the expression of `path`.
    fn expression(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern("^[a-z0-9]{8}$".to_string()),
            value: None,
            sensitive: false,
        }
    }

    /// Which constraint class a clause is about, as an order is compared by.
    fn class(violation: &Violation) -> &'static str {
        match violation.kind {
            ViolationKind::MinLength(_) => "floor",
            ViolationKind::MaxLength(_) => "ceiling",
            ViolationKind::Pattern(_) => "expression",
            _ => "other",
        }
    }

    /// The member paths and the constraint class of each clause, as the pairs an order is
    /// compared by.
    fn stated(violations: &[&Violation]) -> Vec<(String, &'static str)> {
        violations
            .iter()
            .map(|violation| (violation.path.clone(), class(violation)))
            .collect()
    }

    /// One row of the table below: the case, the clauses as collected, and the paths with
    /// their constraint classes in the order stated.
    type Row = (
        &'static str,
        Vec<Violation>,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: every member's length bounds are stated ahead of the expression on the same
    /// value — either bound — and every other class behind it, whichever order the walk
    /// collected the clauses in, and the members themselves stay where the walk reported
    /// them.
    #[test]
    fn every_members_length_bounds_are_stated_ahead_of_its_expression() {
        // (case, the clauses as collected, the paths and classes as stated)
        let rows: Vec<Row> = vec![
            (
                "a member past its length maximum: the bound leads",
                vec![ceiling("auditReportId"), expression("auditReportId")],
                vec![
                    ("auditReportId", "ceiling"),
                    ("auditReportId", "expression"),
                ],
            ),
            (
                "the same clauses collected expression-first: the bound still leads",
                vec![expression("auditReportId"), ceiling("auditReportId")],
                vec![
                    ("auditReportId", "ceiling"),
                    ("auditReportId", "expression"),
                ],
            ),
            (
                "the same member under its length minimum: the bound leads there too",
                vec![expression("auditReportId"), floor("auditReportId")],
                vec![("auditReportId", "floor"), ("auditReportId", "expression")],
            ),
            (
                "a member outside another class as well: it trails the expression",
                vec![
                    range("auditReportId"),
                    expression("auditReportId"),
                    ceiling("auditReportId"),
                ],
                vec![
                    ("auditReportId", "ceiling"),
                    ("auditReportId", "expression"),
                    ("auditReportId", "other"),
                ],
            ),
            (
                "a member nested in a structure: stated by the rule, not by the depth",
                vec![
                    expression("report.auditReportId"),
                    ceiling("report.auditReportId"),
                ],
                vec![
                    ("report.auditReportId", "ceiling"),
                    ("report.auditReportId", "expression"),
                ],
            ),
            (
                "a member of another shape past its maximum: the bound leads",
                vec![
                    expression("certificateAuthorityConfiguration.subject.country"),
                    ceiling("certificateAuthorityConfiguration.subject.country"),
                ],
                vec![
                    (
                        "certificateAuthorityConfiguration.subject.country",
                        "ceiling",
                    ),
                    (
                        "certificateAuthorityConfiguration.subject.country",
                        "expression",
                    ),
                ],
            ),
            (
                "a member under its minimum: the bound leads there too",
                vec![
                    expression("certificateAuthorityArn"),
                    floor("certificateAuthorityArn"),
                ],
                vec![
                    ("certificateAuthorityArn", "floor"),
                    ("certificateAuthorityArn", "expression"),
                ],
            ),
            (
                "two members at once: each stated the same way, where it was found",
                vec![
                    expression("certificateAuthorityArn"),
                    floor("certificateAuthorityArn"),
                    expression("auditReportId"),
                    ceiling("auditReportId"),
                ],
                vec![
                    ("certificateAuthorityArn", "floor"),
                    ("certificateAuthorityArn", "expression"),
                    ("auditReportId", "ceiling"),
                    ("auditReportId", "expression"),
                ],
            ),
            (
                "one clause per member: nothing to order",
                vec![floor("auditReportId"), floor("certificateAuthorityArn")],
                vec![
                    ("auditReportId", "floor"),
                    ("certificateAuthorityArn", "floor"),
                ],
            ),
        ];

        for (case, collected, expected) in rows {
            let actual = stated(&in_stated_clause_order(&collected));
            let expected: Vec<(String, &'static str)> = expected
                .into_iter()
                .map(|(path, class)| (path.to_string(), class))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
