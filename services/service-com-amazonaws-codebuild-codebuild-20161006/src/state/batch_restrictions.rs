// SPDX-License-Identifier: CC0-1.0

//! What a batch build's RESTRICTIONS may name.
//!
//! `BatchRestrictions$computeTypesAllowed` is "an array of strings that specify the compute
//! types that are allowed for the batch build", and the model types those strings as
//! `NonEmptyString` (`ComputeTypesAllowed`, whose member carries only `@length(min: 1)`) —
//! so the constraint walk admits any non-empty text and the VALUE question belongs to the
//! service: the compute types a batch build may be restricted to are the compute types this
//! service HAS, which the model declares as `ComputeType`'s value set.
//!
//! A restriction naming anything else could never be satisfied by any build of the batch,
//! so it is refused wherever a batch configuration is ACCEPTED rather than persisted — the
//! `buildBatchConfig` of `CreateProject` and `UpdateProject`, and the
//! `buildBatchConfigOverride` one start call carries for one batch
//! ([`super::build_batch_config_violation`] is where the rule is applied for all three).

/// What CodeBuild states as the reason a batch restriction names a compute type it does not
/// have, carried by the modelled `InvalidInputException`.
///
/// Wholly fixed text — recorded behaviour, as the model states no message for the error: it
/// names the restriction at fault and quotes neither the rejected value nor the set of
/// compute types that would be accepted, so every unknown value is refused with the same
/// words and a client can key on them.
pub const INVALID_BATCH_COMPUTE_TYPE_MESSAGE: &str = "Compute type is invalid in AllowedComputeTypes";

/// Why `value` cannot be one of the compute types a batch build may be restricted to, as
/// the message the modelled `InvalidInputException` carries — or `None` when it can.
///
/// The set is the model's own (`crate::ops::types::COMPUTE_TYPE_VALUES`, the values
/// `ComputeType` declares), so a compute type the model gains is admitted here without
/// another edit, and the comparison is exact: a value in another case, or carrying
/// whitespace, is not one of the identifiers CodeBuild knows.
pub fn batch_compute_type_violation(value: &str) -> Option<String> {
    (!crate::ops::types::COMPUTE_TYPE_VALUES.contains(&value))
        .then(|| INVALID_BATCH_COMPUTE_TYPE_MESSAGE.to_string())
}

/// Why `restrictions` cannot restrict a batch build, as the message the modelled
/// `InvalidInputException` carries — or `None` when it can.
///
/// The one rule here is [`batch_compute_type_violation`], applied to every compute type the
/// restriction names; the FIRST value at fault decides the refusal, which is the same
/// sentence for all of them. The fleets a restriction may name
/// (`BatchRestrictions$fleetsAllowed`) are not judged here: a fleet is a resource of this
/// account rather than a value of a closed set, and a restriction naming a fleet the
/// account does not hold is answered when a batch build is started under it.
pub fn batch_restrictions_violation(
    restrictions: &crate::ops::types::BatchRestrictions,
) -> Option<String> {
    restrictions
        .compute_types_allowed
        .iter()
        .flatten()
        .find_map(|value| batch_compute_type_violation(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a compute type a batch restriction may name is one of the model's own
    /// `ComputeType` values, and anything else is refused with CodeBuild's one sentence for
    /// that class.
    ///
    /// The accepted rows are the model's WHOLE catalogue, so a value cannot be admitted by a
    /// list written here; the refused rows span the forms an unknown value takes — a value of
    /// another enumerated type of this service, a modelled value in the wrong case or carrying
    /// whitespace, a plausible but undeclared size, and the empty string.
    #[test]
    fn only_a_modelled_compute_type_may_be_allowed_for_a_batch() {
        for value in crate::ops::types::COMPUTE_TYPE_VALUES {
            assert_eq!(
                batch_compute_type_violation(value),
                None,
                "case {value:?}: a modelled compute type must be allowed, got {:?}",
                batch_compute_type_violation(value)
            );
        }
        for value in [
            "BUILD_GENERAL1_HUGE",
            "build_general1_small",
            " BUILD_GENERAL1_SMALL",
            "BUILD_GENERAL1_SMALL ",
            "BUILD_LAMBDA_16GB",
            "LINUX_CONTAINER",
            "",
        ] {
            assert_eq!(
                batch_compute_type_violation(value).as_deref(),
                Some(INVALID_BATCH_COMPUTE_TYPE_MESSAGE),
                "case {value:?}: expected CodeBuild's invalid-compute-type sentence, got {:?}",
                batch_compute_type_violation(value)
            );
        }
    }

    /// RULE: the restriction as a WHOLE is judged by that same rule — a restriction naming
    /// only modelled compute types restricts a batch, one naming any other value does not, and
    /// a restriction that names no compute type at all restricts nothing about them.
    #[test]
    fn a_restriction_is_judged_by_every_compute_type_it_names() {
        let rows: [(&str, Option<Vec<String>>, bool); 5] = [
            ("no compute types at all", None, true),
            ("an empty list", Some(Vec::new()), true),
            (
                "every modelled value",
                Some(
                    crate::ops::types::COMPUTE_TYPE_VALUES
                        .iter()
                        .map(|value| (*value).to_string())
                        .collect(),
                ),
                true,
            ),
            (
                "one unknown value among modelled ones",
                Some(vec![
                    "BUILD_GENERAL1_SMALL".to_string(),
                    "BUILD_GENERAL1_HUGE".to_string(),
                ]),
                false,
            ),
            (
                "an empty value among modelled ones",
                Some(vec![
                    "BUILD_GENERAL1_SMALL".to_string(),
                    String::new(),
                ]),
                false,
            ),
        ];
        for (case, compute_types_allowed, allowed) in rows {
            let restrictions = crate::ops::types::BatchRestrictions {
                maximum_builds_allowed: None,
                compute_types_allowed,
                fleets_allowed: None,
            };
            let stated = batch_restrictions_violation(&restrictions);
            assert_eq!(
                stated.is_none(),
                allowed,
                "case {case:?}: expected allowed={allowed}, got {stated:?}"
            );
            if !allowed {
                assert_eq!(
                    stated.as_deref(),
                    Some(INVALID_BATCH_COMPUTE_TYPE_MESSAGE),
                    "case {case:?}: expected CodeBuild's invalid-compute-type sentence, got \
                     {stated:?}"
                );
            }
        }
    }
}
