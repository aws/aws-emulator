// SPDX-License-Identifier: CC0-1.0

//! The system tables surface's own refusal of a platform it does not serve.
//!
//! RULE: a value outside the value set `com.amazonaws.emr#SystemTablesPlatform` declares is
//! refused by the system tables surface ITSELF, with HTTP 400, the
//! `ValidationException` that surface declares as its client-input error, and one wholly
//! fixed sentence ([`crate::state::UNSUPPORTED_SYSTEM_TABLES_PLATFORM_MESSAGE`]): the
//! platform is not one it supports. No part of that sentence varies — it echoes neither the
//! rejected value nor the member path nor the admissible set, none of which this surface
//! discloses.
//!
//! The rule belongs to the enumerated TYPE, not to one operation or one position in a
//! request: every member targeting that enum is refused alike — the single-valued member a
//! read narrows by, and the platform each configuration of a put names, nested inside the
//! list that carries it. A refusal is therefore recognised by the admissible value SET the
//! violation carries, which is that enum's ([`crate::ops::types::SYSTEM_TABLES_PLATFORM_VALUES`]),
//! so a member the model adds on that enum needs nothing added here, and every other enum of
//! this model — a mode, a table type — keeps the envelope that words it. The coupling is
//! therefore to the VALUES that enum declares: no other enumerated type of this model declares
//! the same set (read off the generated value-set constants of `crate::ops::types`), and the
//! tests below pin that another value set of this same surface is left where it was.

use smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::SYSTEM_TABLES_PLATFORM_VALUES;

/// The sentence this surface states for a value outside the platform enum, when one of
/// `violations` is such a value. `None` leaves the refusal exactly where it was, which is
/// every refusal of every other member of this model.
pub(super) fn refusal_message(violations: &[Violation]) -> Option<String> {
    violations
        .iter()
        .any(outside_the_platform_value_set)
        .then(|| crate::state::UNSUPPORTED_SYSTEM_TABLES_PLATFORM_MESSAGE.to_string())
}

/// Whether `violation` is a value outside the platform enum: an enum violation whose
/// admissible set is that enum's own set, compared as a SET, since the order a refusal lists
/// an admissible set in is a rendering choice of its own ([`super::enum_value_sets`]).
fn outside_the_platform_value_set(violation: &Violation) -> bool {
    let ViolationKind::EnumValue(admissible) = &violation.kind else {
        return false;
    };
    admissible.len() == SYSTEM_TABLES_PLATFORM_VALUES.len()
        && admissible
            .iter()
            .all(|value| SYSTEM_TABLES_PLATFORM_VALUES.contains(&value.as_str()))
}

#[cfg(test)]
mod tests {
    use smithy_server_runtime::{Violation, ViolationKind};

    use super::refusal_message;
    use crate::ops::types::{SYSTEM_TABLES_MODE_VALUES, SYSTEM_TABLES_PLATFORM_VALUES};

    /// An enum violation at `path` whose admissible set is `admissible`, as the validating
    /// walk records one.
    fn enum_violation(path: &str, value: &str, admissible: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(admissible.iter().map(|v| v.to_string()).collect()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// The sentence is stated for a value outside the platform enum wherever the request
    /// carries it, and for any such value: the read's own member, one nested in a put's
    /// list, and the set listed in any order.
    #[test]
    fn a_value_outside_the_platform_value_set_is_refused_by_the_surfaces_own_sentence() {
        let reordered: Vec<&str> = SYSTEM_TABLES_PLATFORM_VALUES.iter().rev().copied().collect();
        let cases = [
            (
                "the read's own member",
                enum_violation("platform", "EMR_LAMBDA", SYSTEM_TABLES_PLATFORM_VALUES),
            ),
            (
                "a platform nested in a put's list",
                enum_violation(
                    "platforms.1.member.platform",
                    "EMR_ON_PREM",
                    SYSTEM_TABLES_PLATFORM_VALUES,
                ),
            ),
            (
                "a lower-cased platform",
                enum_violation("platform", "emr_ec2", SYSTEM_TABLES_PLATFORM_VALUES),
            ),
            (
                "an empty platform",
                enum_violation("platform", "", SYSTEM_TABLES_PLATFORM_VALUES),
            ),
            (
                "the admissible set listed in another order",
                enum_violation("platform", "EMR_LAMBDA", &reordered),
            ),
        ];
        for (case, violation) in cases {
            let stated = refusal_message(std::slice::from_ref(&violation));
            assert_eq!(
                stated.as_deref(),
                Some(crate::state::UNSUPPORTED_SYSTEM_TABLES_PLATFORM_MESSAGE),
                "case {case:?}: expected the platform sentence, got {stated:?}"
            );
        }
    }

    /// Every other violation of this model is left where it was: another enum's value set,
    /// and a violation that is no enum violation at all.
    #[test]
    fn no_other_violation_is_stated_by_the_platform_sentence() {
        let cases = [
            (
                "a mode outside its own value set",
                enum_violation(
                    "platforms.1.member.systemTables.mode",
                    "SOME",
                    SYSTEM_TABLES_MODE_VALUES,
                ),
            ),
            (
                "an absent member",
                Violation {
                    path: "platforms".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
            ),
            (
                "a list shorter than its bound",
                Violation {
                    path: "platforms".to_string(),
                    kind: ViolationKind::MinLength(1),
                    value: None,
                    sensitive: false,
                },
            ),
        ];
        for (case, violation) in cases {
            let stated = refusal_message(std::slice::from_ref(&violation));
            assert_eq!(
                stated, None,
                "case {case:?}: expected no sentence of this surface, got {stated:?}"
            );
        }
    }
}
