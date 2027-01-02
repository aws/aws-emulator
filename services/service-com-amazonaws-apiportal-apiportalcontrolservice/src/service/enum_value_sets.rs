// SPDX-License-Identifier: CC0-1.0

//! The ORDER this control plane LISTS an enumerated type's admissible values in when it
//! refuses a value outside that type.
//!
//! RULE: a refusal of a value outside an enumerated type names the set that type admits in the
//! order the front door's own TABLE of those values is walked — ascending bucket, the bucket
//! being the low bits of each value's own string hash, a bucket holding more than one value
//! read from the head each was pushed onto
//! ([`::service_common::validation_message::in_hashed_enum_order`], this tree's one derivation
//! of that order, where the width, the fold and the chain direction live) — and NOT in the
//! order the model declares the type's members in.
//!
//! The order is computed from the declared VALUES and their order alone, so it belongs to the
//! enumerated TYPE and not to a member, an operation, a binding or a depth: every member of
//! every operation targeting one type is listed alike, and a type the model gains is listed by
//! the same derivation without a row anywhere. It is the values' own up to the reading of a
//! bucket holding more than one of them, which follows the order they were declared in, so a
//! model revision that reorders a type's declaration moves the listing only where two of that
//! type's values share a bucket. Nothing is added to or dropped from the set — only its order
//! moves — and the order is total, so one type reads the same on every call.
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause, the member
//! path, the value a clause quotes and every requirement sentence stay
//! [`super::submitted_values`]'s and the framework's, so this service cannot word a constraint
//! differently from the services that state the same sentence. Both halves of a clause that can
//! carry such a set reach the order through here: the one stated AT the member the walk
//! reported ([`as_this_service_states_it`]) and the one nested inside
//! `Member must satisfy constraint: [ … ]` for a collection whose ELEMENTS are of an
//! enumerated type ([`listed`]), so the two cannot disagree.

use ::service_common::validation_message::{hashed_enum_order, in_hashed_enum_order};
use ::smithy_server_runtime::Violation;

/// One violation as THIS SERVICE states it: an enumerated type's value set listed in the
/// order the table of that type's admissible values is walked.
///
/// A violation of any other constraint class comes back unchanged, so a refusal carrying no
/// enum clause reads exactly as it would without this module.
pub(super) fn as_this_service_states_it(violation: &Violation) -> Violation {
    in_hashed_enum_order(violation)
}

/// The admissible values of an enumerated type as a clause of this service LISTS them, for
/// the half of a clause that carries a set without a violation of its own: the requirement an
/// element of a collection of that type has to satisfy, read off the model's element shape.
///
/// The same derivation [`as_this_service_states_it`] restates a reported member's set with, so
/// a collection member's nested clause and a scalar member's clause list one type alike.
pub(super) fn listed(declared: &[String]) -> Vec<String> {
    hashed_enum_order(declared)
        .into_iter()
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::ViolationKind;

    /// Enumerated types this model's requests carry, as the model DECLARES them and as a
    /// clause of this service LISTS them.
    ///
    /// Source of the declared halves: the model itself, read in declaration order —
    /// `smithy_query(query="shape", shape="DiscoverySource,ApiSelectionMode,ResourceOwner,
    /// RuleFilterKey,DesiredPublishStatus,TryItState,Status,ProductStatus,Visibility,
    /// ManagedBy,Confidence,Workload,DiscoveryConfigurationStatus")`. The listed halves follow
    /// from the rule this module states and are spelled out rather than computed, so this pins
    /// the listing a caller reads instead of restating the derivation.
    ///
    /// The rows span what the rule generalises over: two-, three-, four- and six-value sets;
    /// types the walk LEAVES where the model puts them (`ResourceOwner`, `Visibility`,
    /// `Confidence`, `ProductStatus`) beside types it MOVES; a type whose listing is the
    /// declaration order reversed (`DiscoverySource`, `TryItState`) beside types whose is not
    /// (`Workload`, `RuleFilterKey`); and one set with a bucket COLLISION (`RuleFilterKey`:
    /// `METHOD` and `PORT` share a bucket and the later-declared `PORT` is listed first).
    const LISTED_VALUE_SETS: &[(&str, &[&str], &[&str])] = &[
        (
            "DiscoverySource",
            &["API_GATEWAY", "ELB", "CLOUDFRONT"],
            &["CLOUDFRONT", "ELB", "API_GATEWAY"],
        ),
        (
            "ApiSelectionMode",
            &["CUSTOM", "RULE_BASED"],
            &["RULE_BASED", "CUSTOM"],
        ),
        (
            "ResourceOwner",
            &["ALL", "SELF", "OTHER_ACCOUNTS"],
            &["ALL", "SELF", "OTHER_ACCOUNTS"],
        ),
        (
            "RuleFilterKey",
            &["ACCOUNT", "HOST", "METHOD", "PATH", "PORT", "RESOURCE_ARN"],
            &["PORT", "METHOD", "PATH", "HOST", "RESOURCE_ARN", "ACCOUNT"],
        ),
        (
            "DesiredPublishStatus",
            &["DISABLED", "PUBLISHED"],
            &["PUBLISHED", "DISABLED"],
        ),
        (
            "TryItState",
            &["DISABLED", "ENABLED"],
            &["ENABLED", "DISABLED"],
        ),
        (
            "Status",
            &["AVAILABLE", "FAILED", "IN_PROGRESS"],
            &["IN_PROGRESS", "AVAILABLE", "FAILED"],
        ),
        (
            "ProductStatus",
            &["ACTIVE", "FAILED", "IN_PROGRESS"],
            &["ACTIVE", "IN_PROGRESS", "FAILED"],
        ),
        (
            "Visibility",
            &["PRIVATE", "PUBLIC"],
            &["PRIVATE", "PUBLIC"],
        ),
        (
            "ManagedBy",
            &["ORGANIZATION", "SELF"],
            &["SELF", "ORGANIZATION"],
        ),
        (
            "Confidence",
            &["HIGH", "LOW", "MEDIUM"],
            &["HIGH", "LOW", "MEDIUM"],
        ),
        ("Workload", &["A2A", "LLM", "MCP"], &["LLM", "A2A", "MCP"]),
        (
            "DiscoveryConfigurationStatus",
            &["DISABLED", "ENABLED", "UPDATING"],
            &["ENABLED", "UPDATING", "DISABLED"],
        ),
    ];

    /// A violation of `path` carrying `value`, outside the enumerated type whose admissible
    /// values are `declared` — the shape the framework's validating walk hands this module.
    fn enum_violation(path: &str, value: &str, declared: &[&str]) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// RULE: every enumerated type of this model is listed in the order the table of its
    /// admissible values is walked — the bucket of each value's own string hash — whichever of
    /// the two orders the set reaches a clause in: the model's declaration order, which is what
    /// the validating walk hands over, and the sorted set this crate's generated constant
    /// carries.
    #[test]
    fn every_enum_of_this_model_is_listed_in_the_order_its_table_is_walked() {
        for (enumerated, declared, expected) in LISTED_VALUE_SETS {
            let listing: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
            let sorted = {
                let mut sorted = declared.to_vec();
                sorted.sort_unstable();
                sorted
            };
            for (case, presented) in [
                (format!("{enumerated}, as declared"), declared.to_vec()),
                (format!("{enumerated}, sorted"), sorted),
            ] {
                let restated =
                    as_this_service_states_it(&enum_violation("member", "NOPE", &presented));
                assert_eq!(
                    restated.kind,
                    ViolationKind::EnumValue(listing.clone()),
                    "case {case:?}: expected the value set listed {listing:?}, got {:?}",
                    restated.kind
                );

                // The nested half of a clause lists the same type the same way.
                let presented: Vec<String> =
                    presented.iter().map(|value| (*value).to_string()).collect();
                let nested = listed(&presented);
                assert_eq!(
                    nested, listing,
                    "case {case:?}: expected a nested clause to list {listing:?}, got {nested:?}"
                );
            }
        }
    }

    /// RULE, on the part of the listing that is the VALUES' alone: a type no two of whose
    /// values share a bucket is listed the same way whatever order the set reached the clause
    /// in, so the listing cannot be read back as "the declaration order, moved".
    #[test]
    fn a_set_without_a_collision_is_listed_alike_whatever_order_it_arrived_in() {
        for (enumerated, declared, expected) in LISTED_VALUE_SETS {
            if *enumerated == COLLIDING_TYPE {
                continue;
            }
            let listing: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
            let reversed: Vec<String> = declared
                .iter()
                .rev()
                .map(|value| (*value).to_string())
                .collect();
            let restated = listed(&reversed);
            assert_eq!(
                restated, listing,
                "case {enumerated:?}: expected the reversed set listed {listing:?}, got \
                 {restated:?}"
            );
        }
    }

    /// The one type of this model two of whose values share a bucket.
    const COLLIDING_TYPE: &str = "RuleFilterKey";

    /// RULE, for the one part of the listing the values alone do not decide: two values that
    /// share a bucket are read from the head each was pushed onto, so the LATER of the two is
    /// listed first — and that is the only pair a differently ordered set moves.
    #[test]
    fn two_values_sharing_a_bucket_are_listed_later_one_first() {
        let declared = ["ACCOUNT", "HOST", "METHOD", "PATH", "PORT", "RESOURCE_ARN"];
        let reversed: Vec<String> = declared
            .iter()
            .rev()
            .map(|value| (*value).to_string())
            .collect();
        let listing = listed(&reversed);
        assert_eq!(
            listing,
            ["METHOD", "PORT", "PATH", "HOST", "RESOURCE_ARN", "ACCOUNT"],
            "case \"the colliding set reversed\": expected only the colliding pair to move, got \
             {listing:?}"
        );
    }


    #[test]
    fn re_ordering_a_value_set_changes_nothing_else_about_the_violation() {
        let reported = enum_violation(
            "apiSelectionConfiguration.ruleFilters.1.member.key",
            "REGION",
            &["ACCOUNT", "HOST", "METHOD", "PATH", "PORT", "RESOURCE_ARN"],
        );
        let restated = as_this_service_states_it(&reported);
        assert_eq!(
            (
                restated.path.as_str(),
                restated.value.as_deref(),
                restated.sensitive
            ),
            (
                "apiSelectionConfiguration.ruleFilters.1.member.key",
                Some("REGION"),
                false
            ),
            "expected only the value set to move, got {restated:?}"
        );
    }

    /// RULE: a violation of any other constraint class is returned exactly as the walk
    /// recorded it, so a refusal carrying no enum clause reads as the framework words it.
    #[test]
    fn a_violation_of_another_class_is_left_alone() {
        for (case, reported) in [
            (
                "a length ceiling",
                Violation {
                    path: "displayName".to_string(),
                    kind: ViolationKind::MaxLength(255),
                    value: Some("a".repeat(256)),
                    sensitive: false,
                },
            ),
            (
                "an absent required member",
                Violation {
                    path: "displayName".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
            ),
            (
                "a numeric ceiling",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("100".to_string()),
                    value: Some("101".to_string()),
                    sensitive: false,
                },
            ),
            (
                "a list below its length floor",
                Violation {
                    path: "discoverySources".to_string(),
                    kind: ViolationKind::MinLength(1),
                    value: Some("0 items".to_string()),
                    sensitive: false,
                },
            ),
        ] {
            let restated = as_this_service_states_it(&reported);
            assert_eq!(
                restated, reported,
                "case {case:?}: expected the violation unchanged, got {restated:?}"
            );
        }
    }
}
