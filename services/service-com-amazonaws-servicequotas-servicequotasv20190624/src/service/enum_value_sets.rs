// SPDX-License-Identifier: CC0-1.0

//! The order Service Quotas lists an enumerated type's value set in when it refuses a
//! value outside it.
//!
//! A constraint clause about an enum member states which values that type admits
//! (`Member must satisfy enum value set: [<values>]`). The VALUES are the model's, and
//! the whole bracketed sentence is fixed text of the refusal, but the ORDER the values
//! are listed in is the service's own: for the level an applied quota is reported at it
//! is neither the order the model declares them in nor any sort of them, so it cannot be
//! derived from the model and is carried here, one row per type this service states an
//! order for.
//!
//! The rows are this service's data; everything done WITH them is
//! `service_common::validation_message`'s — [`StatedEnumValueSets`] is its row type and
//! [`in_stated_enum_order`] its reader — so the clause, the envelope and the error code
//! stay with the one place that writes them and only the order of a value set moves. A
//! row is matched on the value SET, so every member targeting one type — in any
//! operation, at any depth — states that type's set in the one order, and a type this
//! service states no order for is reported exactly as the model declares it.

use ::service_common::validation_message::{in_stated_enum_order, StatedEnumValueSets};
use aws_smithy_schema_server::constraints::Violation;

/// `AppliedLevelEnum`'s values as the MODEL declares them
/// (`smithy_query(query="shape", shape="AppliedLevelEnum")`).
const APPLIED_LEVEL_DECLARED: &[&str] = &["ACCOUNT", "RESOURCE", "ALL"];

/// The same three values in the order this service STATES them, which is recorded
/// behaviour: the refusal of a `QuotaAppliedAtLevel` outside the set lists the widest
/// level first, ahead of the two planes it covers, rather than in the declaration order
/// above (which is also not a sort of the values).
const APPLIED_LEVEL_STATED: &[&str] = &["ALL", "ACCOUNT", "RESOURCE"];

/// Every enumerated value set this service states an order for.
///
/// One row per type whose stated order is known to differ from the order it reaches a
/// clause in; a value set absent from this table is stated as the model declares it,
/// because this service has shown no other order for it.
const STATED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> =
    &[(APPLIED_LEVEL_DECLARED, APPLIED_LEVEL_STATED)];

/// `violation` with an enumerated type's value set stated in the order this service lists
/// it ([`STATED_ENUM_VALUE_SETS`]); every other violation, and every set no order is
/// stated for, is returned unchanged.
pub(crate) fn in_published_order(violation: &Violation) -> Violation {
    in_stated_enum_order(violation, STATED_ENUM_VALUE_SETS)
}

#[cfg(test)]
mod tests {
    use super::*;

    use aws_smithy_schema_server::constraints::ViolationKind;

    /// One enum violation at `path` over `allowed`, as the validating walk reports one.
    fn enum_violation(path: &str, allowed: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(
                allowed.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: None,
            sensitive: false,
        }
    }

    /// The values a violation's clause lists, in the order it lists them.
    fn listed(violation: &Violation) -> Vec<String> {
        match &violation.kind {
            ViolationKind::EnumValue(values) => values.clone(),
            other => panic!("case {other:?}: expected an enum value set"),
        }
    }

    /// RULE: the applied-level value set is stated in this service's order however the
    /// schema presented it, and the rest of the violation is untouched.
    #[test]
    fn the_applied_level_set_is_stated_in_the_services_order() {
        // Rows: the declaration order, the stated order itself (already right), and a
        // rotation of the same set — a row is matched on the SET, not on its order.
        let cases: &[(&str, &[&str])] = &[
            ("the declaration order", APPLIED_LEVEL_DECLARED),
            ("the stated order", APPLIED_LEVEL_STATED),
            ("a rotation of the set", &["RESOURCE", "ALL", "ACCOUNT"]),
        ];
        for (case, declared) in cases {
            let reported = enum_violation("quotaAppliedAtLevel", declared);
            let stated = in_published_order(&reported);
            assert_eq!(
                listed(&stated),
                APPLIED_LEVEL_STATED,
                "case {case}: expected {APPLIED_LEVEL_STATED:?}, got {:?}",
                listed(&stated)
            );
            assert_eq!(
                (stated.path.as_str(), stated.sensitive),
                (reported.path.as_str(), reported.sensitive),
                "case {case}: only the order of the value set may move"
            );
        }
    }

    /// RULE: a value set this service states no order for keeps the model's order, and a
    /// violation of another constraint is passed through unchanged.
    #[test]
    fn every_other_violation_is_passed_through() {
        // `RequestStatus`' members, which no row of this table names.
        let other_set: &[&str] = &["PENDING", "CASE_OPENED", "APPROVED"];
        let reported = enum_violation("status", other_set);
        assert_eq!(
            listed(&in_published_order(&reported)),
            other_set,
            "case an unstated value set: expected the model's order {other_set:?}, got {:?}",
            listed(&in_published_order(&reported))
        );

        let below_range = Violation {
            path: "maxResults".to_string(),
            kind: ViolationKind::MinValue("1".to_string()),
            value: Some("0".to_string()),
            sensitive: false,
        };
        assert_eq!(
            in_published_order(&below_range).kind,
            below_range.kind,
            "case a range violation: expected it unchanged, got {:?}",
            in_published_order(&below_range).kind
        );
    }
}
