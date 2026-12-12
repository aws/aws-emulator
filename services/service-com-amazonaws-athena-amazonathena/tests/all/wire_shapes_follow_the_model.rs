// SPDX-License-Identifier: CC0-1.0

//! Every structure this service answers through, measured against the Smithy model ON DISK.
//!
//! THE RULE UNDER TEST: the wire form of a structure IS the model's own member list — one
//! member per member the model declares on that shape, under the model's name for it, at a
//! position of its own — plus the members this service reports that the model does not declare,
//! each of which sits in a namespace of its own rather than claiming to be modelled, and each of
//! which comes AFTER every member the model declares. A shape the model declares nothing of at
//! all is wholly this service's, and every member of it sits in that same namespace.
//!
//! WHY THAT IS PINNED HERE. Most of this service's shapes are declared through
//! `#[smithy_macros::smithy(shape = ...)]`, which derives the member list FROM the model and
//! refuses both a Rust field no member backs and a member no field backs — so for those the rule
//! is measured by the compiler on every build. The shapes that carry a member the model does not
//! declare cannot use that derive at all (see `ops::types::recorded_member_wire`): their member
//! names, their kinds and their positions are written out by hand, so a model refresh that adds,
//! renames or drops a member on one of them leaves the hand-written list stale with nothing
//! failing. This suite is what fails instead — including when the model starts DECLARING a member
//! this service has been reporting as recorded behaviour, which is the signal to move that member
//! into the model's own place in the list and put the derive back.
//!
//! WHICH MEMBERS ARE THIS SERVICE'S OWN IS READ OFF THE SCHEMA, never restated here. A member the
//! model does not declare is exactly the one whose shape id sits in [`RECORDED_NAMESPACE`] — the
//! `recorded(...)` form of the member declaration is what puts it there — so each row below names
//! a shape and the schema the codec drives it through, and every expectation this suite measures
//! against comes from the model on disk or from that schema. A hand-written second copy of those
//! member names here would restate, in a file nobody declaring one is editing, a fact the schema
//! already carries: the two copies then disagree the moment a shape legitimately gains a member
//! this service reports, and this suite fails for a wire form that is right. What such a member
//! CARRIES is recorded behaviour, pinned on the wire where that behaviour is pinned
//! (`work_group_upgrade_agent_state.rs`, `query_execution_detail.rs`), not against the model.
//!
//! The rows span the class the rule generalises over: shapes with one member this service reports
//! and shapes with two; such a member that is a scalar, a structure and a list; shapes that are
//! wholly recorded, which the model declares no shape for; and — as the contrast the rule holds
//! for just the same — shapes declared through the derive, which carry no such member at all.
//! Every row's expectation is read from `smithy-model/com-amazonaws-athena-amazonathena.json`,
//! the model this crate is compiled against, and none of it is written out here.

use std::collections::BTreeSet;

use aws_smithy_schema::Schema;
use serde_json::Value;
use service_com_amazonaws_athena_amazonathena::ops::types::{
    CAPACITY_ALLOCATION_SCHEMA, CAPACITY_RESERVATION_SCHEMA, COLUMN_INFO_SCHEMA,
    ENGINE_VERSION_SCHEMA, GET_QUERY_EXECUTION_OUTPUT_SCHEMA, GET_QUERY_RESULTS_OUTPUT_SCHEMA,
    MANAGED_QUERY_RESULTS_CONFIGURATION_SCHEMA, MANAGED_QUERY_RESULTS_TIME_TO_LIVE_SCHEMA,
    QUERY_EXECUTION_DETAIL_SCHEMA, QUERY_EXECUTION_DETAIL_STATS_SCHEMA,
    QUERY_EXECUTION_DETAIL_STATUS_SCHEMA, QUERY_EXECUTION_SCHEMA, QUERY_EXECUTION_STATUS_SCHEMA,
    RECORDED_NAMESPACE, RESULT_ROW_SCHEMA, RESULT_SET_METADATA_SCHEMA, RESULT_SET_SCHEMA,
    SYSTEM_TABLE_STATUS_SCHEMA, UPGRADE_AGENT_CONFIGURATION_SCHEMA,
    WORK_GROUP_CONFIGURATION_SCHEMA, WORK_GROUP_SUMMARY_SCHEMA,
};

/// The model this crate is built from: the very file `#[smithy_macros::smithy(shape = ...)]`
/// reads, so what is asserted here cannot disagree with what the crate compiled against.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-athena-amazonathena.json"
);

/// The namespace the model declares this service's own shapes in.
const SERVICE_NAMESPACE: &str = "com.amazonaws.athena";

/// One shape under test: the schema this service reads and writes it through, which is what
/// carries the shape's member list, the wire names and the positions an answer carries.
struct Case {
    /// The shape's local name, which is also the name the model declares it under.
    local: &'static str,
    /// The schema the codec drives the shape through.
    schema: &'static Schema,
}

/// The model, parsed.
fn model() -> Value {
    let text = std::fs::read_to_string(MODEL_PATH)
        .unwrap_or_else(|error| panic!("the model at {MODEL_PATH} must be readable: {error}"));
    serde_json::from_str(&text).expect("the model must parse as JSON")
}

/// The members the model declares on the service's `local` shape, or `None` when it declares no
/// such shape at all.
fn modelled_members(model: &Value, local: &str) -> Option<BTreeSet<String>> {
    let shape = model
        .get("shapes")
        .and_then(|shapes| shapes.get(format!("{SERVICE_NAMESPACE}#{local}")))?;
    Some(
        shape
            .get("members")
            .and_then(Value::as_object)
            .map(|members| members.keys().cloned().collect())
            .unwrap_or_default(),
    )
}

/// The wire names a schema's members carry, in the order the schema names them.
fn member_names(case: &Case) -> Vec<&'static str> {
    case.schema
        .members()
        .iter()
        .copied()
        .map(|member| {
            member
                .member_name()
                .unwrap_or_else(|| panic!("case {:?}: every struct member names a member", case.local))
        })
        .collect()
}

/// The members of `case` this service reports beyond the model: the ones whose shape id sits in
/// [`RECORDED_NAMESPACE`], read off the schema itself rather than restated here.
fn reported_members(case: &Case) -> BTreeSet<String> {
    case.schema
        .members()
        .iter()
        .copied()
        .filter(|member| member.shape_id().namespace() == RECORDED_NAMESPACE)
        .map(|member| {
            member
                .member_name()
                .expect("a struct member names a member")
                .to_string()
        })
        .collect()
}

/// The shapes the model declares, as this service writes them: each one's hand-written or derived
/// member list.
///
/// The hand-written ones are the `ath_schema_and_codec!` blocks of `ops::types`
/// (`capacity_reservation_wire`, `engine_version_wire`, `managed_query_results_wire`,
/// `work_group_configuration_wire`, `work_group_summary_wire`, `get_query_results_types`,
/// `get_query_execution_types`); the rest are declared through the derive and carry no member
/// beyond the model's own, and are here because the rule holds for them just the same.
fn modelled_cases() -> Vec<Case> {
    vec![
        Case {
            local: "EngineVersion",
            schema: ENGINE_VERSION_SCHEMA,
        },
        Case {
            local: "WorkGroupConfiguration",
            schema: WORK_GROUP_CONFIGURATION_SCHEMA,
        },
        Case {
            local: "CapacityReservation",
            schema: CAPACITY_RESERVATION_SCHEMA,
        },
        Case {
            local: "CapacityAllocation",
            schema: CAPACITY_ALLOCATION_SCHEMA,
        },
        Case {
            local: "ManagedQueryResultsConfiguration",
            schema: MANAGED_QUERY_RESULTS_CONFIGURATION_SCHEMA,
        },
        Case {
            local: "GetQueryResultsOutput",
            schema: GET_QUERY_RESULTS_OUTPUT_SCHEMA,
        },
        Case {
            local: "ResultSet",
            schema: RESULT_SET_SCHEMA,
        },
        Case {
            local: "GetQueryExecutionOutput",
            schema: GET_QUERY_EXECUTION_OUTPUT_SCHEMA,
        },
        Case {
            local: "QueryExecution",
            schema: QUERY_EXECUTION_SCHEMA,
        },
        Case {
            local: "QueryExecutionStatus",
            schema: QUERY_EXECUTION_STATUS_SCHEMA,
        },
        Case {
            local: "WorkGroupSummary",
            schema: WORK_GROUP_SUMMARY_SCHEMA,
        },
        Case {
            local: "SystemTableStatus",
            schema: SYSTEM_TABLE_STATUS_SCHEMA,
        },
        Case {
            local: "ResultSetMetadata",
            schema: RESULT_SET_METADATA_SCHEMA,
        },
        Case {
            local: "ColumnInfo",
            schema: COLUMN_INFO_SCHEMA,
        },
    ]
}

/// The shapes that are wholly this service's: the flattened views, the retention and the
/// upgrade-agent state it reports beside the modelled ones, which the model declares no shape
/// for.
fn recorded_cases() -> Vec<Case> {
    vec![
        Case {
            local: "ManagedQueryResultsTimeToLive",
            schema: MANAGED_QUERY_RESULTS_TIME_TO_LIVE_SCHEMA,
        },
        Case {
            local: "QueryExecutionDetail",
            schema: QUERY_EXECUTION_DETAIL_SCHEMA,
        },
        Case {
            local: "QueryExecutionDetailStatus",
            schema: QUERY_EXECUTION_DETAIL_STATUS_SCHEMA,
        },
        Case {
            local: "QueryExecutionDetailStats",
            schema: QUERY_EXECUTION_DETAIL_STATS_SCHEMA,
        },
        Case {
            local: "ResultRow",
            schema: RESULT_ROW_SCHEMA,
        },
        Case {
            local: "UpgradeAgentConfiguration",
            schema: UPGRADE_AGENT_CONFIGURATION_SCHEMA,
        },
    ]
}

/// RULE: a shape the model declares carries exactly the members the model declares on it, under
/// the model's names, plus the members this service reports beyond them — which are the ones the
/// schema names in [`RECORDED_NAMESPACE`], so the members named in the model's own namespace are
/// exactly the model's own.
#[test]
fn a_modelled_shape_carries_exactly_the_members_the_model_declares() {
    let model = model();
    for case in modelled_cases() {
        let local = case.local;
        let modelled = modelled_members(&model, local).unwrap_or_else(|| {
            panic!("case {local:?}: the model must declare {SERVICE_NAMESPACE}#{local}")
        });
        let names = member_names(&case);
        let reported = reported_members(&case);

        let expected: BTreeSet<String> = modelled.iter().cloned().chain(reported.clone()).collect();
        let actual: BTreeSet<String> = names.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            actual, expected,
            "case {local:?}: expected the model's members {modelled:?} plus the members this \
             service reports {reported:?}, got {actual:?}"
        );
        assert_eq!(
            names.len(),
            actual.len(),
            "case {local:?}: expected one member per name, got {names:?}"
        );

        let claimed_modelled: BTreeSet<String> = actual.difference(&reported).cloned().collect();
        assert_eq!(
            claimed_modelled, modelled,
            "case {local:?}: expected the members named in {SERVICE_NAMESPACE:?} to be exactly \
             the model's {modelled:?}, got {claimed_modelled:?}"
        );
    }
}

/// RULE: of a shape the model declares, every member the model declares is named in the service's
/// own namespace and every member it does not is named in the namespace this service reports its
/// own members in — so a member the model has STARTED declaring fails here rather than going on
/// being reported as recorded behaviour.
#[test]
fn a_recorded_member_is_the_only_one_outside_the_models_namespace() {
    let model = model();
    for case in modelled_cases() {
        let local = case.local;
        let modelled = modelled_members(&model, local).unwrap_or_else(|| {
            panic!("case {local:?}: the model must declare {SERVICE_NAMESPACE}#{local}")
        });

        let shape_id = case.schema.shape_id();
        assert_eq!(
            (shape_id.namespace(), shape_id.shape_name()),
            (SERVICE_NAMESPACE, local),
            "case {local:?}: expected the shape named as the model names it, got {:?}#{:?}",
            shape_id.namespace(),
            shape_id.shape_name()
        );

        for member in case.schema.members() {
            let name = member.member_name().expect("a struct member names a member");
            let expected = if modelled.contains(name) {
                SERVICE_NAMESPACE
            } else {
                RECORDED_NAMESPACE
            };
            assert_eq!(
                member.shape_id().namespace(),
                expected,
                "case {local:?}: member {name:?} is {} by the model, so expected it named in \
                 {expected:?}, got {:?}",
                if modelled.contains(name) {
                    "declared"
                } else {
                    "not declared"
                },
                member.shape_id().namespace()
            );
        }
    }
}

/// RULE: on a shape the model declares, every member this service reports beyond the model comes
/// AFTER every member the model declares — the model's own members keep the positions its order
/// gives them, so a model refresh that declares one more member appends it at the next position
/// instead of renumbering a member the codec already dispatches reads on.
#[test]
fn a_member_beyond_the_model_comes_after_every_member_the_model_declares() {
    for case in modelled_cases() {
        let local = case.local;
        let names = member_names(&case);
        let beyond_the_model: Vec<bool> = case
            .schema
            .members()
            .iter()
            .copied()
            .map(|member| member.shape_id().namespace() == RECORDED_NAMESPACE)
            .collect();
        let first_reported = beyond_the_model.iter().position(|reported| *reported);
        let last_modelled = beyond_the_model.iter().rposition(|reported| !*reported);
        if let (Some(first), Some(last)) = (first_reported, last_modelled) {
            assert!(
                first > last,
                "case {local:?}: expected every member this service reports beyond the model \
                 after every member the model declares, got one it reports at position {first} \
                 and one the model declares at position {last} in {names:?}"
            );
        }
    }
}

/// RULE: a shape the model declares nothing of is wholly this service's — the model declares no
/// shape of that name, and the shape and every member of it are named in the namespace this
/// service reports its own in.
#[test]
fn a_wholly_recorded_shape_is_not_one_the_model_declares() {
    let model = model();
    for case in recorded_cases() {
        let local = case.local;
        assert!(
            modelled_members(&model, local).is_none(),
            "case {local:?}: the model now declares {SERVICE_NAMESPACE}#{local}, so this shape \
             is no longer wholly this service's: declare it through the derive instead, got the \
             members {:?}",
            modelled_members(&model, local)
        );

        let shape_id = case.schema.shape_id();
        assert_eq!(
            (shape_id.namespace(), shape_id.shape_name()),
            (RECORDED_NAMESPACE, local),
            "case {local:?}: expected the shape named in {RECORDED_NAMESPACE:?}, got {:?}#{:?}",
            shape_id.namespace(),
            shape_id.shape_name()
        );

        let names = member_names(&case);
        assert!(
            !names.is_empty(),
            "case {local:?}: expected a shape this service answers through to carry members, \
             got {names:?}"
        );
        let actual: BTreeSet<String> = names.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            names.len(),
            actual.len(),
            "case {local:?}: expected one member per name, got {names:?}"
        );
        for member in case.schema.members() {
            let name = member.member_name().expect("a struct member names a member");
            assert_eq!(
                member.shape_id().namespace(),
                RECORDED_NAMESPACE,
                "case {local:?}: member {name:?} is this service's own, so expected it named in \
                 {RECORDED_NAMESPACE:?}, got {:?}",
                member.shape_id().namespace()
            );
        }
    }
}

/// RULE: a member's POSITION is its index in the member list — the positions of a shape's members
/// are exactly `0..member count`, each held by one member — because that index is what the codec
/// dispatches a read on, so two members sharing one (or a list skipping one) would read a value
/// into the wrong field or into none.
#[test]
fn every_member_holds_one_position_in_its_shapes_member_list() {
    for case in modelled_cases().into_iter().chain(recorded_cases()) {
        let local = case.local;
        let members = case.schema.members();
        let positions: Vec<Option<usize>> = members
            .iter()
            .copied()
            .map(Schema::member_index)
            .collect();
        let expected: Vec<Option<usize>> = (0..members.len()).map(Some).collect();
        assert_eq!(
            positions, expected,
            "case {local:?}: expected every member at its own position, got {positions:?} for \
             the members {:?}",
            member_names(&case)
        );
    }
}
