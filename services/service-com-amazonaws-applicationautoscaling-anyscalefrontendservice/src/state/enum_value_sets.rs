// SPDX-License-Identifier: CC0-1.0

//! The order a constraint clause LISTS an enumerated type's admissible values in.
//!
//! A value outside an enumerated type is refused with a clause that names the set the member
//! had to come from — `Member must satisfy enum value set: [<values>]` — and the order that set
//! is listed in is this validator's rather than the model's: the admissible values are held in a
//! hash table keyed on each value's own text and the table is enumerated, so a refusal lists
//! them by ascending bucket, with two values that share a bucket listed in the order that
//! bucket's chain was filled — which for this front door is the order the table the values were
//! HANDED IN holds them, that one being sized for their count rather than grown to it and
//! filled from the values themselves
//! ([`::service_common::validation_message::in_tabled_enum_order_by_value`], this tree's one
//! derivation of those tables and that walk, where the widths, the fold and the chain direction
//! live). The two widths agree for a count away from a doubling boundary, where the listing is
//! the single table's; they part at one, where a listed bucket's chain follows the handed
//! table's buckets before the values' own text.
//!
//! The order is computed from the declared values alone, so it belongs to the enumerated TYPE
//! and not to a member, an operation or a depth: every member of every operation targeting one
//! type is listed alike, and a type the model gains is listed by the same derivation without a
//! row anywhere. Nothing is added to or dropped from the set — only its order moves.
//!
//! A type whose set the SERVICE states for itself carries a row of its own
//! ([`STATED_VALUE_SETS`]), holding both halves the walk cannot supply: the values the service
//! names, which for a type the shipped model has fallen behind are more than the model declares,
//! and the order it names them in, where that order is not the one the walk computes. A row is
//! matched on the value set the model declares, so it belongs to the TYPE exactly as the walk's
//! order does — every member targeting that type, of any operation and at any depth, states the
//! one set — and stating a value the model does not declare never ADMITS it, since what a member
//! accepts is the enumerated type it targets.
//!
//! Nothing about the SENTENCE is this module's: the counted envelope, the clause, the member
//! path and the requirement each constraint class states stay with the framework and the shared
//! home for boundary-refusal wording ([`::service_common::validation_message`]), so this service
//! cannot word a constraint differently from the services that state the same sentence. The two
//! layers that can word such a clause both reach the order through here: the refusal this
//! service renders before any handler runs ([`crate::service`]) and the one a handler reaches
//! for a value the validating walk did not judge ([`crate::state::check_enum`]).

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::service_common::validation_message::{
    in_stated_enum_order, in_tabled_enum_order_by_value, stated_enum_value_set,
    tabled_enum_order_by_value, StatedEnumValueSets,
};

/// The values the shipped model declares for the type a scaling policy names its KIND from
/// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#PolicyType")`).
///
/// This half of the row is what a clause is MATCHED on, and the halves are matched as sets, so
/// it is written as the model declares the values.
const POLICY_TYPE_DECLARED: &[&str] = &["StepScaling", "TargetTrackingScaling", "PredictiveScaling"];

/// The policy types this service STATES for that type, in the order it states them.
///
/// SOURCE: the service's own refusal of a value outside the set, which lists FOUR values — the
/// three the shipped model declares plus the right-sizing one the live service also names — in
/// the values' own text order. Both halves of that are the service's rather than the model's:
/// the set is what the service tells a caller it accepts, so a caller is not told that a value
/// the service names is unknown to it, and this type's listing is one the table walk above does
/// not compute, so the order is carried here rather than derived.
///
/// Stating a value the shipped model does not declare does not ADMIT it: which values a member
/// accepts is the enumerated type the member targets, checked by the framework's own constraint
/// walk, so a request carrying the right-sizing type is still refused. That gap is the shipped
/// model's staleness against the live service, and closing it is a change to the model rather
/// than to how a refusal is worded; what this row fixes is the refusal that told a caller the
/// type does not exist at all.
const POLICY_TYPE_STATED: &[&str] = &[
    "PredictiveScaling",
    "RightSizing",
    "StepScaling",
    "TargetTrackingScaling",
];

/// One row per enumerated type whose listing is the SERVICE's own rather than the one the table
/// walk computes from the values. A type with no row here is listed by that walk, which is what
/// this service's other enumerated types are recorded listing their sets in.
const STATED_VALUE_SETS: &StatedEnumValueSets<'static> =
    &[(POLICY_TYPE_DECLARED, POLICY_TYPE_STATED)];

/// The values this service states for the type whose admissible set is `values`, or `None` for
/// a type it states no set of.
fn stated(values: &[&str]) -> Option<&'static [&'static str]> {
    let declared: Vec<String> = values.iter().map(|value| (*value).to_string()).collect();
    stated_enum_value_set(&declared, STATED_VALUE_SETS)
}

/// `values` as a clause states them between its brackets: the set this service states for the
/// type, in the order it states it, and otherwise the values listed in the table's order —
/// comma-separated either way.
#[must_use]
pub fn listed(values: &[&str]) -> String {
    match stated(values) {
        Some(service) => service.join(", "),
        None => tabled_enum_order_by_value(values).join(", "),
    }
}

/// `violation` with an enumerated type's value set as this service states it — the stated set
/// where it states one, else the declared set listed in the table's order — and any other
/// violation returned unchanged.
#[must_use]
pub fn listing_the_value_set(violation: &Violation) -> Violation {
    match &violation.kind {
        ViolationKind::EnumValue(declared)
            if stated_enum_value_set(declared, STATED_VALUE_SETS).is_some() =>
        {
            in_stated_enum_order(violation, STATED_VALUE_SETS)
        }
        _ => in_tabled_enum_order_by_value(violation),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        POLICY_TYPE_VALUES, SCALABLE_DIMENSION_VALUES, SERVICE_NAMESPACE_VALUES,
    };
    use ::service_common::submitted_collections::{map_entry_bucket, map_entry_table_buckets};
    use ::service_common::validation_message::handed_enum_table_buckets;

    /// The `ServiceNamespace` set as a clause lists it.
    ///
    /// The VALUES are the model's own
    /// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ServiceNamespace")`);
    /// the ORDER is the one the validator's table is walked in, and is spelled out here rather
    /// than computed, so this pins the listing a caller reads instead of restating the
    /// derivation. `comprehend`, `rds` and `sagemaker` share one bucket and `cassandra` and
    /// `ec2` another, each listed in value order.
    const LISTED_NAMESPACES: &str = "comprehend, rds, sagemaker, appstream, elasticmapreduce, \
                                     dynamodb, lambda, ecs, cassandra, ec2, neptune, kafka, \
                                     workspaces, custom-resource, elasticache";

    /// RULE: an enumerated type's set is listed in its table's order, whatever order the values
    /// reached the clause in — so the listing is the same for the set the model declares (the
    /// order the validating walk hands over) and for the sorted set this crate's generated
    /// constant carries.
    #[test]
    fn a_value_set_is_listed_in_its_table_order() {
        // The model's own declaration order, as the validating walk hands it over.
        let declared = [
            "ecs",
            "elasticmapreduce",
            "ec2",
            "appstream",
            "dynamodb",
            "rds",
            "sagemaker",
            "custom-resource",
            "comprehend",
            "lambda",
            "cassandra",
            "kafka",
            "elasticache",
            "neptune",
            "workspaces",
        ];
        for (case, values) in [
            ("the model's declaration order", &declared[..]),
            ("the sorted set this crate carries", SERVICE_NAMESPACE_VALUES),
        ] {
            let actual = listed(values);
            assert_eq!(
                actual, LISTED_NAMESPACES,
                "case {case:?}: expected {LISTED_NAMESPACES:?}, got {actual:?}"
            );
        }
    }

    /// The `ScalableDimension` set as a clause lists it.
    ///
    /// The VALUES are the model's own
    /// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalableDimension")`);
    /// the ORDER is the one the validator's tables are walked in, spelled out here rather than
    /// computed, so this pins the listing a caller reads instead of restating the derivation.
    /// Twenty-four values is a count at which the listed table's width and the handed table's
    /// part, so the first listed bucket — which holds `cassandra:table:WriteCapacityUnits`,
    /// `dynamodb:index:ReadCapacityUnits` and `cassandra:table:ReadCapacityUnits` — is read in
    /// the handed table's order of them rather than in their own.
    const LISTED_DIMENSIONS: &str =
        "cassandra:table:WriteCapacityUnits, dynamodb:index:ReadCapacityUnits, \
         cassandra:table:ReadCapacityUnits, dynamodb:index:WriteCapacityUnits, \
         appstream:fleet:DesiredCapacity, sagemaker:inference-component:DesiredCopyCount, \
         comprehend:document-classifier-endpoint:DesiredInferenceUnits, \
         ec2:spot-fleet-request:TargetCapacity, rds:cluster:ReadReplicaCount, \
         elasticache:cache-cluster:Nodes, elasticache:replication-group:Replicas, \
         workspaces:workspacespool:DesiredUserSessions, \
         sagemaker:variant:DesiredProvisionedConcurrency, dynamodb:table:WriteCapacityUnits, \
         kafka:broker-storage:VolumeSize, ecs:service:DesiredCount, \
         sagemaker:variant:DesiredInstanceCount, \
         comprehend:entity-recognizer-endpoint:DesiredInferenceUnits, \
         dynamodb:table:ReadCapacityUnits, lambda:function:ProvisionedConcurrency, \
         custom-resource:ResourceType:Property, neptune:cluster:ReadReplicaCount, \
         elasticache:replication-group:NodeGroups, elasticmapreduce:instancegroup:InstanceCount";

    /// RULE, over the OTHER enumerated type this service's members carry — twenty-four values
    /// rather than fifteen, so tables of their own widths: the set is RE-ORDERED and nothing
    /// else. Every value the model declares is listed exactly once, in ascending listed bucket,
    /// two values of one listed bucket in the handed table's order of them and only then in
    /// value order.
    #[test]
    fn every_declared_value_is_listed_once_in_bucket_order() {
        for (case, values) in [
            (
                "the model's declaration order",
                SCALABLE_DIMENSION_VALUES.to_vec(),
            ),
            ("the same set reversed", {
                let mut reversed = SCALABLE_DIMENSION_VALUES.to_vec();
                reversed.reverse();
                reversed
            }),
        ] {
            let actual = listed(&values);
            assert_eq!(
                actual, LISTED_DIMENSIONS,
                "case {case:?}: expected {LISTED_DIMENSIONS:?}, got {actual:?}"
            );
        }

        let stated = listed(SCALABLE_DIMENSION_VALUES);
        let listed: Vec<&str> = stated.split(", ").collect();

        let mut held = listed.clone();
        held.sort_unstable();
        let mut declared = SCALABLE_DIMENSION_VALUES.to_vec();
        declared.sort_unstable();
        assert_eq!(
            held, declared,
            "case \"the listed set\": expected every declared value exactly once, got {listed:?}"
        );

        let buckets = map_entry_table_buckets(listed.len());
        let handed = handed_enum_table_buckets(listed.len());
        let mut previous: Option<(usize, usize, &str)> = None;
        for value in &listed {
            let position = (
                map_entry_bucket(value, buckets),
                map_entry_bucket(value, handed),
                *value,
            );
            if let Some(earlier) = previous {
                assert!(
                    earlier < position,
                    "case {value:?}: expected a listed bucket at or after {}, inside one a handed \
                     bucket at or after {}, and inside one of those a value after {:?}, got \
                     {position:?}",
                    earlier.0,
                    earlier.1,
                    earlier.2
                );
            }
            previous = Some(position);
        }
    }

    /// The `PolicyType` set as a clause states it: the four values the service names, in their
    /// own text order.
    ///
    /// The three the shipped model declares are its own
    /// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#PolicyType")`);
    /// the fourth and the order are the service's ([`POLICY_TYPE_STATED`]), spelled out here
    /// rather than computed, so this pins the listing a caller reads.
    const STATED_POLICY_TYPES: &str =
        "PredictiveScaling, RightSizing, StepScaling, TargetTrackingScaling";

    /// RULE: a type this service states a set of is stated exactly that set, whatever order its
    /// declared values reached the clause in — so the listing is the same for the model's own
    /// declaration order, for the sorted set this crate's generated constant carries and for
    /// either reversed.
    #[test]
    fn a_stated_value_set_is_stated_as_the_service_states_it() {
        let declared = ["StepScaling", "TargetTrackingScaling", "PredictiveScaling"];
        let mut reversed = POLICY_TYPE_VALUES.to_vec();
        reversed.reverse();
        for (case, values) in [
            ("the model's declaration order", declared.to_vec()),
            (
                "the sorted set this crate carries",
                POLICY_TYPE_VALUES.to_vec(),
            ),
            ("the same set reversed", reversed),
        ] {
            let actual = listed(&values);
            assert_eq!(
                actual, STATED_POLICY_TYPES,
                "case {case:?}: expected {STATED_POLICY_TYPES:?}, got {actual:?}"
            );
        }

        // The stated set HOLDS every value the model declares: a row states more than the model
        // does, never fewer.
        let stated: Vec<&str> = STATED_POLICY_TYPES.split(", ").collect();
        for declared in POLICY_TYPE_VALUES {
            assert!(
                stated.contains(declared),
                "case {declared:?}: expected the stated set to hold every declared value, got \
                 {stated:?}"
            );
        }
    }

    /// RULE, through the violation a clause is worded from rather than through a value set a
    /// handler holds: the stated set replaces the declared one, the member path and the echoed
    /// value are untouched, and a type with no row keeps the table's own listing.
    #[test]
    fn a_worded_clause_states_the_same_sets() {
        for (case, declared, expected) in [
            (
                "a type this service states a set of",
                POLICY_TYPE_VALUES.to_vec(),
                STATED_POLICY_TYPES,
            ),
            (
                "a type it states none of",
                SERVICE_NAMESPACE_VALUES.to_vec(),
                LISTED_NAMESPACES,
            ),
        ] {
            let violation = Violation {
                path: "policyType".to_string(),
                kind: ViolationKind::EnumValue(
                    declared.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("SimpleScaling".to_string()),
                sensitive: false,
            };
            let stated = listing_the_value_set(&violation);
            let ViolationKind::EnumValue(values) = &stated.kind else {
                panic!("case {case:?}: expected the restated violation to carry a value set");
            };
            let actual = values.join(", ");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert_eq!(
                (stated.path.as_str(), stated.value.as_deref()),
                (violation.path.as_str(), violation.value.as_deref()),
                "case {case:?}: expected only the value set to move, got {stated:?}"
            );
        }
    }

    /// RULE: a violation of any other constraint class is handed back untouched.
    #[test]
    fn only_an_enumerated_value_set_is_restated() {
        let violation = Violation {
            path: "policyName".to_string(),
            kind: ViolationKind::MaxLength(256),
            value: Some("a-policy".to_string()),
            sensitive: false,
        };
        assert_eq!(
            listing_the_value_set(&violation).message(),
            violation.message(),
            "case \"a clause that states no enumerated value set\": expected the framework's own \
             text, got {:?}",
            listing_the_value_set(&violation).message()
        );
    }
}
