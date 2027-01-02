// SPDX-License-Identifier: CC0-1.0

//! The `WorkspaceProperties` member set this service parses, persists and reports, end to
//! end over each wire protocol its model declares.
//!
//! Every case drives a real `MultiServiceRouter` with this service mounted on one shared
//! engine, so each assertion is about what a client would see.
//!
//! The rule under test, stated over the SET of property objects a client can submit rather
//! than over any one recorded request: wherever this service reports the properties a
//! request asked for — the `WorkspaceProperties` echoed in a `CreateWorkspaces`
//! `FailedRequests` entry, the one reported for a created WorkSpace in `PendingRequests`,
//! and the one `DescribeWorkspaces` reports for it later — EVERY member the request
//! submitted comes back unchanged. The member set is the whole declared one, which
//! includes `RecycleMode`: AWS carries that member while the published model snapshot does
//! not declare it, so this crate declares it itself (see
//! `smithy-model/LOCAL-ADDITIONS.md` and `src/ops/types/workspace_properties_types.rs`).
//!
//! The members the service fills in for the caller are the two switch-like properties a
//! WorkSpace always has one value of, an omitted `RunningMode` and an omitted
//! `RecycleMode`; that resolution has its own suite
//! (`create_workspaces_effective_properties`) and here only shapes what each case must
//! come back as.
//!
//! Two further rules, both about the member set the model itself declares:
//!
//! * Every value an enum member's shape declares is a value a request may carry: a property
//!   object naming any of them is accepted and reported back with that value, and one naming
//!   a value no declared shape carries is refused. The values come from the model's own
//!   catalogues, so a refreshed model is driven over the wire as it stands rather than over a
//!   list written out here.
//! * This model declares `rpcv2Cbor` beside `awsJson1_1`
//!   (`smithy_query(query="service_info")` reports both), and a service that declares several
//!   protocols serves each request in the protocol THAT request names — `POST
//!   /service/{Service}/operation/{Operation}` with `smithy-protocol: rpc-v2-cbor` and a CBOR
//!   body for the one, `POST /` with `X-Amz-Target` and a JSON body for the other. Both decode
//!   to the same modelled input and are served by the same operation over the same store, so a
//!   property object submitted over either wire is reported back over both, and each answer
//!   carries the framing markers of the protocol that carried the call.
//!
//! The last two tests pin the local declaration against the model itself: the snapshot's
//! own member list, which the local declaration must cover in full and which must still not
//! declare `RecycleMode`, and every shape the overlay restates, compared declaration for
//! declaration with the snapshot's. A refreshed snapshot that declares the member, adds one
//! the overlay does not restate, or changes a target, value set or constraint fails there
//! rather than silently narrowing what the service accepts or reports.
//!
//! Two more pin the ARRANGEMENT a refresh has to leave in place, which is what makes the
//! member reach the wire at all: the shape is ONE Rust type whichever module path reaches
//! it — the generated namespace every module rendered from the snapshot imports as much as
//! the module the declaration lives in — and every member the two models declare between
//! them rides through a create and a later describe on its own, not only beside the others.

use std::any::TypeId;
use std::collections::BTreeSet;

use aws_smithy_cbor::data::Type;
use aws_smithy_cbor::{Decoder, Encoder};
use serde_json::{json, Map, Value};
// `WorkspaceProperties` under two names, reached by the two module paths this crate resolves
// the shape by: the generated namespace every module rendered from the snapshot imports
// (`use super::*` in `create_workspaces_types.rs` and the others), and the module the one
// declaration lives in. They must be ONE type — see
// `the_properties_shape_is_one_type_whichever_module_path_reaches_it`.
use service_com_amazonaws_workspaces_workspacesservice::ops::types::WorkspaceProperties as PropertiesThroughTypes;
use service_com_amazonaws_workspaces_workspacesservice::ops::types::{
    WorkspaceRequest, A_G_A_MODE_FOR_WORK_SPACE_ENUM_VALUES,
    A_G_A_PREFERRED_PROTOCOL_FOR_WORK_SPACE_VALUES, COMPUTE_VALUES, OPERATING_SYSTEM_NAME_VALUES,
    PROTOCOL_VALUES, RUNNING_MODE_VALUES,
};
use service_com_amazonaws_workspaces_workspacesservice::service::types_local::workspace_properties_types::WorkspaceProperties as PropertiesAsDeclared;
use smithy_server_runtime::MultiServiceRouter;

use crate::account_links::error_code;
use crate::create_workspaces_validation::amazon_bundle_ids;
use crate::workspace_lifecycle::{
    call, describe_one, effective_properties, emulator_with_engine, register_directory, settle,
};

/// The published model snapshot this crate is generated from, embedded at compile time so
/// the local declaration is checked against the model rather than against a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-workspaces-workspacesservice.json"
));

/// The overlay model the local `WorkspaceProperties` declaration is generated from,
/// embedded for the same reason: what it restates of the snapshot must still match it.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

/// The shape the local declaration is of.
const PROPERTIES_SHAPE: &str = "com.amazonaws.workspaces#WorkspaceProperties";
/// The shape the overlay adds, which the snapshot declares nowhere.
const RECYCLE_MODE_SHAPE: &str = "com.amazonaws.workspaces#RecycleMode";
/// The one restated shape the overlay deliberately declares without its members: codegen
/// resolves a STRUCTURE member through the Rust field's type (the modelled type in
/// `shared_types`), reading only the shape's type from the model.
const ACCELERATOR_SHAPE: &str = "com.amazonaws.workspaces#GlobalAcceleratorForWorkSpace";

/// The member this crate declares locally, which the snapshot does not.
const LOCAL_MEMBER: &str = "RecycleMode";

/// A directory this suite registers, so an element naming it is satisfiable. Matches the
/// model's `DirectoryId` pattern `^(d-[0-9a-f]{8,63}$)|(wsd-[0-9a-z]{8,63}$)$`.
const REGISTERED_DIRECTORY: &str = "d-0b0bca5caa";
/// A directory nobody registers, so an element naming it cannot be satisfied — which is
/// what puts its echo in `FailedRequests`.
const UNREGISTERED_DIRECTORY: &str = "wsd-0nowhere00";

/// One value for every member the properties shape declares.
///
/// The values come from the model: the enum members from the `*_VALUES` catalogues this
/// crate re-exports (`RunningMode`, `Compute`, `Protocol`, `OperatingSystemName` and the
/// two Global Accelerator enums), the auto-stop timeout in the 60-minute intervals
/// `WorkspaceProperties$RunningModeAutoStopTimeoutInMinutes` documents. `RecycleMode` is an
/// open string, so its value is simply one a request may carry.
fn every_member() -> Value {
    let auto_stop = RUNNING_MODE_VALUES
        .iter()
        .copied()
        .find(|mode| *mode == "AUTO_STOP")
        .expect("the model's RunningMode enum declares AUTO_STOP");
    json!({
        "RunningMode": auto_stop,
        "RunningModeAutoStopTimeoutInMinutes": 60,
        "RootVolumeSizeGib": 80,
        "UserVolumeSizeGib": 100,
        "ComputeTypeName": COMPUTE_VALUES[0],
        "Protocols": PROTOCOL_VALUES.to_vec(),
        "OperatingSystemName": OPERATING_SYSTEM_NAME_VALUES[0],
        "GlobalAccelerator": {
            "Mode": A_G_A_MODE_FOR_WORK_SPACE_ENUM_VALUES[0],
            "PreferredProtocol": A_G_A_PREFERRED_PROTOCOL_FOR_WORK_SPACE_VALUES[0],
        },
        "NestedVirtualizationEnabled": true,
        LOCAL_MEMBER: "DISABLED",
    })
}

/// The rows the rule is asserted over. They differ along what it generalises over: whether
/// the locally declared member is submitted at all, which value it carries, and how many of
/// the other members ride along.
fn property_rows() -> Vec<(&'static str, Value)> {
    let last_mode = RUNNING_MODE_VALUES
        .last()
        .expect("the model's RunningMode enum has values");
    vec![
        (
            "the local member alone",
            json!({ LOCAL_MEMBER: "DISABLED" }),
        ),
        (
            // Another value of the same member: nothing about it is fixed to one string.
            "the local member, another value",
            json!({ LOCAL_MEMBER: "ENABLED" }),
        ),
        (
            // It is an open string in the absence of a published value set, so a value
            // nothing publishes travels as sent rather than being normalised or refused.
            "the local member, an unpublished value",
            json!({ LOCAL_MEMBER: "disabled-for-now" }),
        ),
        (
            "the local member beside a submitted running mode",
            json!({ "RunningMode": last_mode, LOCAL_MEMBER: "ENABLED" }),
        ),
        ("every declared member", every_member()),
        (
            // No local member submitted: the service resolves it, like the running mode,
            // so what comes back carries its resolved value rather than nothing.
            "the modelled members only",
            json!({ "RunningMode": last_mode, "RootVolumeSizeGib": 80 }),
        ),
    ]
}

/// What a submitted property object must be reported as: itself, plus the members the
/// service resolves for a request that left them out.
fn expected(submitted: &Value) -> Value {
    effective_properties(Some(submitted))
}

/// One create element carrying `properties`.
fn element(directory_id: &str, user_name: &str, bundle_id: &str, properties: &Value) -> Value {
    json!({
        "DirectoryId": directory_id,
        "UserName": user_name,
        "BundleId": bundle_id,
        "WorkspaceProperties": properties,
    })
}

/// Submit `element` as a one-element `CreateWorkspaces` batch and return
/// `(failed, pending)`.
async fn submit_one(router: &MultiServiceRouter, element: &Value) -> (Vec<Value>, Vec<Value>) {
    let (status, body) = call(
        router,
        "CreateWorkspaces",
        &json!({ "Workspaces": [element] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {element:?}: CreateWorkspaces must answer 200, body {body:?}"
    );
    let failed = body["FailedRequests"]
        .as_array()
        .unwrap_or_else(|| panic!("case {element:?}: FailedRequests must be a list, got {body:?}"))
        .clone();
    let pending = body["PendingRequests"]
        .as_array()
        .unwrap_or_else(|| panic!("case {element:?}: PendingRequests must be a list, got {body:?}"))
        .clone();
    (failed, pending)
}

/// The `members` object of the snapshot's `WorkspaceProperties` shape.
fn snapshot_property_members() -> Map<String, Value> {
    model_shapes(SNAPSHOT)[PROPERTIES_SHAPE]["members"]
        .as_object()
        .unwrap_or_else(|| panic!("the snapshot must declare WorkspaceProperties with members"))
        .clone()
}

/// The `shapes` object of one model document.
fn model_shapes(model: &str) -> Value {
    let parsed: Value = serde_json::from_str(model).expect("a model document must be JSON");
    let shapes = parsed["shapes"]
        .as_object()
        .unwrap_or_else(|| panic!("a model document must carry a shapes object"))
        .clone();
    Value::Object(shapes)
}

/// `declaration` with every documentation trait dropped, recursively — and with a traits
/// object left empty by that dropped too, so a member the snapshot documents and nothing
/// else compares equal to the same member restated with no traits at all.
///
/// Documentation is prose: the overlay restates what codegen READS — targets, types, enum
/// values and constraint traits — so comparing declarations has to ignore the one trait
/// that carries no behaviour.
fn without_docs(declaration: &Value) -> Value {
    match declaration {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .filter(|(key, _)| key.as_str() != "smithy.api#documentation")
                .map(|(key, value)| (key.clone(), without_docs(value)))
                .filter(|(key, value)| {
                    key.as_str() != "traits" || !value.as_object().is_some_and(Map::is_empty)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_docs).collect()),
        other => other.clone(),
    }
}

#[tokio::test]
async fn a_refused_element_echoes_every_property_member_it_submitted() {
    let (router, _engine) = emulator_with_engine();
    let bundles = amazon_bundle_ids(&router).await;
    let bundle = bundles[0].clone();

    for (case, submitted) in property_rows() {
        // The directory is what makes the element unsatisfiable, so the bundle is a real
        // catalog bundle: the refusal is about the resource, the echo about the request.
        let sent = element(UNREGISTERED_DIRECTORY, "probe", &bundle, &submitted);
        let (failed, pending) = submit_one(&router, &sent).await;
        assert!(
            pending.is_empty(),
            "case {case:?}: nothing may be created for a refused element, got {pending:?}"
        );
        assert_eq!(
            failed.len(),
            1,
            "case {case:?}: the unsatisfiable element gets its own entry, got {failed:?}"
        );
        let echoed = &failed[0]["WorkspaceRequest"]["WorkspaceProperties"];
        assert_eq!(
            echoed,
            &expected(&submitted),
            "case {case:?}: expected the echo to carry {:?}, got {echoed:?}",
            expected(&submitted)
        );
    }
}

#[tokio::test]
async fn a_created_workspace_keeps_every_property_member_it_was_created_with() {
    let (router, engine) = emulator_with_engine();
    let bundles = amazon_bundle_ids(&router).await;
    let bundle = bundles[bundles.len() / 2].clone();
    register_directory(&router, REGISTERED_DIRECTORY).await;

    for (index, (case, submitted)) in property_rows().into_iter().enumerate() {
        // One user per row: a directory user holds at most one WorkSpace.
        let user_name = format!("user{index}");
        let sent = element(REGISTERED_DIRECTORY, &user_name, &bundle, &submitted);
        let (failed, pending) = submit_one(&router, &sent).await;
        assert!(
            failed.is_empty(),
            "case {case:?}: a satisfiable element must not fail, got {failed:?}"
        );
        assert_eq!(
            pending.len(),
            1,
            "case {case:?}: the element must be created, got {pending:?}"
        );
        assert_eq!(
            &pending[0]["WorkspaceProperties"],
            &expected(&submitted),
            "case {case:?}: expected PendingRequests to report {:?}, got {:?}",
            expected(&submitted),
            pending[0]
        );

        // Read back through the reader a client would use: the properties the create
        // stored are the properties a later describe reports.
        let workspace_id = pending[0]["WorkspaceId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted WorkspaceId, got {pending:?}"))
            .to_string();
        settle(&engine);
        let described = describe_one(&router, &workspace_id).await;
        assert_eq!(
            &described["WorkspaceProperties"],
            &expected(&submitted),
            "case {case:?}: expected DescribeWorkspaces to report {:?}, got {described:?}",
            expected(&submitted)
        );
    }
}

#[test]
fn the_overlay_restates_the_snapshot_exactly_but_for_the_member_it_adds() {
    // The overlay is what the local declaration is generated from, so anything it restates
    // of the snapshot — a member's target, a shape's type, an enum's values, a constraint
    // trait — must still BE what the snapshot says, or the type on the wire would be
    // narrower or wider than the model without any other test noticing.
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);
    let restated = overlay
        .as_object()
        .expect("the overlay carries a shapes object");

    for (shape_id, declared) in restated {
        if shape_id == RECYCLE_MODE_SHAPE {
            assert!(
                snapshot[shape_id].is_null(),
                "the snapshot now declares {shape_id}, so the local declaration should give \
                 way to the modelled shape"
            );
            continue;
        }
        let modelled = &snapshot[shape_id];
        assert!(
            !modelled.is_null(),
            "the overlay restates {shape_id}, which the snapshot no longer declares"
        );

        if shape_id == PROPERTIES_SHAPE {
            // The one shape that differs on purpose: the snapshot's members, restated as
            // the snapshot declares them, plus the member AWS carries and it does not.
            let declared_members = declared["members"]
                .as_object()
                .expect("the overlay declares the properties members");
            let modelled_members = modelled["members"]
                .as_object()
                .expect("the snapshot declares the properties members");
            for (member, modelled_member) in modelled_members {
                assert_eq!(
                    without_docs(&declared_members[member]),
                    without_docs(modelled_member),
                    "member {member} of {shape_id} must be restated as the snapshot declares \
                     it, got {:?}",
                    declared_members.get(member)
                );
            }
            let added: Vec<&String> = declared_members
                .keys()
                .filter(|member| !modelled_members.contains_key(*member))
                .collect();
            assert_eq!(
                added,
                vec![LOCAL_MEMBER],
                "{shape_id} may add {LOCAL_MEMBER} and nothing else, added {added:?}"
            );
            continue;
        }

        if shape_id == ACCELERATOR_SHAPE {
            // Declared without its members on purpose (see the constant): only the type is
            // read from the model, and the modelled Rust type carries the members.
            assert_eq!(
                declared["type"], modelled["type"],
                "{shape_id} must be restated with the type the snapshot gives it"
            );
            assert!(
                declared["members"]
                    .as_object()
                    .is_some_and(serde_json::Map::is_empty),
                "{shape_id} is restated for its type alone, so it must declare no members"
            );
            continue;
        }

        assert_eq!(
            without_docs(declared),
            without_docs(modelled),
            "{shape_id} must be restated exactly as the snapshot declares it"
        );
    }
}

#[tokio::test]
async fn the_declared_member_set_covers_the_snapshot_and_the_member_it_lacks() {
    // Half one: the local declaration covers the snapshot's own member list, and adds
    // exactly the member the snapshot does not declare.
    let snapshot_members = snapshot_property_members();
    assert!(
        !snapshot_members.contains_key(LOCAL_MEMBER),
        "the snapshot now declares {LOCAL_MEMBER}, so the local declaration should give way \
         to the modelled member; snapshot members {:?}",
        snapshot_members.keys().collect::<Vec<_>>()
    );
    let submitted = every_member();
    let submitted_members = submitted
        .as_object()
        .expect("the row is an object")
        .keys()
        .cloned()
        .collect::<Vec<String>>();
    for member in snapshot_members.keys() {
        assert!(
            submitted_members.contains(member),
            "the snapshot declares {member}, which this suite must drive through the wire; \
             submitted {submitted_members:?}"
        );
    }
    assert_eq!(
        submitted_members.len(),
        snapshot_members.len() + 1,
        "the declared set is the snapshot's members plus {LOCAL_MEMBER} only; submitted \
         {submitted_members:?}, snapshot {:?}",
        snapshot_members.keys().collect::<Vec<_>>()
    );

    // Half two: that whole set survives the trip, in the echo and in the stored WorkSpace.
    let (router, engine) = emulator_with_engine();
    let bundles = amazon_bundle_ids(&router).await;
    let bundle = bundles[bundles.len() - 1].clone();

    let sent = element(REGISTERED_DIRECTORY, "probe", &bundle, &submitted);
    let (failed, _) = submit_one(&router, &sent).await;
    assert_eq!(
        failed.len(),
        1,
        "the element is unsatisfiable before its directory is registered, got {failed:?}"
    );
    assert_eq!(
        &failed[0]["WorkspaceRequest"]["WorkspaceProperties"],
        &submitted,
        "the echo must carry every declared member as submitted, got {failed:?}"
    );

    register_directory(&router, REGISTERED_DIRECTORY).await;
    // The retry a client makes with the echo it got back asks for the same WorkSpace.
    let echoed = failed[0]["WorkspaceRequest"].clone();
    let (failed, pending) = submit_one(&router, &echoed).await;
    assert!(
        failed.is_empty(),
        "the retry of {echoed:?} must be satisfiable, got {failed:?}"
    );
    assert_eq!(
        pending.len(),
        1,
        "the retry creates the WorkSpace, got {pending:?}"
    );
    let workspace_id = pending[0]["WorkspaceId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted WorkspaceId, got {pending:?}"))
        .to_string();
    settle(&engine);
    let described = describe_one(&router, &workspace_id).await;
    assert_eq!(
        &described["WorkspaceProperties"], &submitted,
        "the stored WorkSpace must keep every declared member, got {described:?}"
    );
}

#[tokio::test]
async fn every_operating_system_the_model_declares_is_carried_and_reported() {
    // The catalogue is the model's own (`OPERATING_SYSTEM_NAME_VALUES`, rendered from the
    // `OperatingSystemName` enum), so every value the model declares is driven over the wire
    // — including the ones no recording carries — and a model that declares more is driven
    // over them too without this suite being rewritten.
    let (router, engine) = emulator_with_engine();
    let bundles = amazon_bundle_ids(&router).await;
    let bundle = bundles[0].clone();
    register_directory(&router, REGISTERED_DIRECTORY).await;

    for (index, operating_system) in OPERATING_SYSTEM_NAME_VALUES.iter().enumerate() {
        let submitted = json!({
            "OperatingSystemName": operating_system,
            "ComputeTypeName": COMPUTE_VALUES[index % COMPUTE_VALUES.len()],
        });
        // One user per row: a directory user holds at most one WorkSpace.
        let user_name = format!("osuser{index}");
        let sent = element(REGISTERED_DIRECTORY, &user_name, &bundle, &submitted);
        let (failed, pending) = submit_one(&router, &sent).await;
        assert!(
            failed.is_empty(),
            "case {operating_system:?}: a value the model declares must be accepted, got \
             {failed:?}"
        );
        assert_eq!(
            pending.len(),
            1,
            "case {operating_system:?}: the element must be created, got {pending:?}"
        );
        assert_eq!(
            &pending[0]["WorkspaceProperties"],
            &expected(&submitted),
            "case {operating_system:?}: expected PendingRequests to report {:?}, got {:?}",
            expected(&submitted),
            pending[0]
        );

        let workspace_id = pending[0]["WorkspaceId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {operating_system:?}: a minted WorkspaceId, got {pending:?}")
            })
            .to_string();
        settle(&engine);
        let described = describe_one(&router, &workspace_id).await;
        assert_eq!(
            &described["WorkspaceProperties"],
            &expected(&submitted),
            "case {operating_system:?}: expected DescribeWorkspaces to report {:?}, got \
             {described:?}",
            expected(&submitted)
        );
    }
}

#[tokio::test]
async fn a_property_value_no_declared_shape_carries_is_refused() {
    let (router, _engine) = emulator_with_engine();
    let bundles = amazon_bundle_ids(&router).await;
    let bundle = bundles[0].clone();
    register_directory(&router, REGISTERED_DIRECTORY).await;

    // One row per enum member of the properties shape, each carrying a value its own shape
    // does not declare: the refusal is about the member's value set, not about one member.
    let rows: Vec<(&str, Value)> = vec![
        (
            "an operating system no OperatingSystemName value names",
            json!({ "OperatingSystemName": "WINDOWS_3_11" }),
        ),
        (
            "a compute type no Compute value names",
            json!({ "ComputeTypeName": "SUPERPOWER" }),
        ),
        (
            "a running mode no RunningMode value names",
            json!({ "RunningMode": "SOMETIMES_ON" }),
        ),
        (
            "a protocol no Protocol value names",
            json!({ "Protocols": ["TELNET"] }),
        ),
        (
            // The nested structure's own enum members: the rule is the member's declared
            // value set, wherever in the shape that member sits.
            "an accelerator mode no AGAModeForWorkSpaceEnum value names",
            json!({ "GlobalAccelerator": { "Mode": "ENABLED_SOMETIMES" } }),
        ),
        (
            "an accelerator protocol no AGAPreferredProtocolForWorkSpace value names",
            json!({
                "GlobalAccelerator": {
                    "Mode": A_G_A_MODE_FOR_WORK_SPACE_ENUM_VALUES[0],
                    "PreferredProtocol": "SCTP",
                },
            }),
        ),
    ];

    for (case, submitted) in rows {
        let sent = element(REGISTERED_DIRECTORY, "probe", &bundle, &submitted);
        let (status, body) = call(
            &router,
            "CreateWorkspaces",
            &json!({ "Workspaces": [sent] }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside the member's declared set must be refused, got \
             {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
    }
}

// ============================================================================
// The second wire protocol this model declares
// ============================================================================

/// The `{Service}` label of this service's `rpcv2Cbor` paths: the local name of the model's
/// service shape (`smithy_query(query="service_info")` -> service `WorkspacesService`), which
/// is also the `X-Amz-Target` prefix of its `awsJson1_1` framing.
const SERVICE_LABEL: &str = "WorkspacesService";

/// The header the `rpcv2Cbor` specification requires on every request and response of that
/// protocol, and the value it carries.
const SMITHY_PROTOCOL: (&str, &str) = ("smithy-protocol", "rpc-v2-cbor");

/// The media type that protocol carries its bodies under.
const CBOR_MEDIA_TYPE: &str = "application/cbor";

/// How a CBOR request writes its container headers. Both forms are CBOR and both are what
/// some client sends, so every call below is made in each.
///
/// `pub(crate)`: the suites beside this one reach this protocol through [`cbor_call_as`] rather
/// than building a second CBOR encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lengths {
    /// Every map and array declares its entry count up front.
    Declared,
    /// Every map and array is opened and closed by a break, as the framework's own serializer
    /// writes them.
    Indefinite,
}

impl Lengths {
    /// Both framings, for a case that is sent in each.
    const BOTH: [Self; 2] = [Self::Declared, Self::Indefinite];

    /// How a case names this framing.
    pub(crate) fn case(self) -> &'static str {
        match self {
            Self::Declared => "declared lengths",
            Self::Indefinite => "indefinite lengths",
        }
    }
}

/// One answer a CBOR call earns: the status, the framing markers the response carries, and
/// its decoded body.
///
/// `pub(crate)`: see [`Lengths`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    content_type: String,
    smithy_protocol: String,
    pub(crate) body: Value,
}

/// `value` as the CBOR item carrying the same members, with container lengths written as
/// `lengths` says.
///
/// Encoded with the CBOR implementation the framework's own codec is built on, so the bytes a
/// case sends are the bytes a client of this protocol sends.
fn cbor_bytes(value: &Value, lengths: Lengths) -> Vec<u8> {
    fn write(encoder: &mut Encoder, value: &Value, lengths: Lengths) {
        match value {
            Value::Null => {
                encoder.null();
            }
            Value::Bool(flag) => {
                encoder.boolean(*flag);
            }
            Value::Number(number) => match number.as_i64() {
                Some(whole) => {
                    encoder.long(whole);
                }
                None => {
                    encoder.double(number.as_f64().unwrap_or_default());
                }
            },
            Value::String(text) => {
                encoder.str(text);
            }
            Value::Array(elements) => {
                match lengths {
                    Lengths::Declared => encoder.array(elements.len()),
                    Lengths::Indefinite => encoder.begin_array(),
                };
                for element in elements {
                    write(encoder, element, lengths);
                }
                if lengths == Lengths::Indefinite {
                    encoder.end();
                }
            }
            Value::Object(members) => {
                match lengths {
                    Lengths::Declared => encoder.map(members.len()),
                    Lengths::Indefinite => encoder.begin_map(),
                };
                for (name, held) in members {
                    encoder.str(name);
                    write(encoder, held, lengths);
                }
                if lengths == Lengths::Indefinite {
                    encoder.end();
                }
            }
        }
    }
    let mut encoder = Encoder::new(Vec::new());
    write(&mut encoder, value, lengths);
    encoder.into_writer()
}

/// A CBOR response body as the value a client of this protocol decodes, decoded with the same
/// implementation rather than scanned as bytes — so what an assertion reads is the WHOLE
/// decoded answer.
fn decoded_cbor(body: &[u8]) -> Value {
    fn read(decoder: &mut Decoder<'_>) -> Value {
        let datatype = decoder
            .datatype()
            .unwrap_or_else(|error| panic!("the body ends where an item was expected: {error}"));
        match datatype {
            Type::String | Type::StringIndef => Value::String(
                decoder
                    .string()
                    .unwrap_or_else(|error| panic!("a text item does not read: {error}")),
            ),
            Type::Bool => Value::Bool(
                decoder
                    .boolean()
                    .unwrap_or_else(|error| panic!("a boolean does not read: {error}")),
            ),
            Type::U8 | Type::U16 | Type::U32 | Type::U64 | Type::I8 | Type::I16 | Type::I32
            | Type::I64 | Type::Int => Value::Number(
                decoder
                    .long()
                    .unwrap_or_else(|error| panic!("a whole number does not read: {error}"))
                    .into(),
            ),
            Type::F16 | Type::F32 | Type::F64 => number(
                decoder
                    .double()
                    .unwrap_or_else(|error| panic!("a number does not read: {error}")),
            ),
            Type::Null => {
                decoder.null().expect("a null reads");
                Value::Null
            }
            // A timestamp: this protocol writes one as a TAGGED number of epoch seconds,
            // where the other wire writes the bare number, so it is read back as that number
            // and the two answers compare on the same instant.
            Type::Tag => number(
                decoder
                    .timestamp()
                    .unwrap_or_else(|error| panic!("a timestamp does not read: {error}"))
                    .as_secs_f64(),
            ),
            Type::Array | Type::ArrayIndef => {
                let declared = decoder
                    .list()
                    .unwrap_or_else(|error| panic!("an array header does not read: {error}"));
                let mut elements = Vec::new();
                while !at_end(decoder, declared, elements.len()) {
                    elements.push(read(decoder));
                }
                end_container(decoder, declared);
                Value::Array(elements)
            }
            Type::Map | Type::MapIndef => {
                let declared = decoder
                    .map()
                    .unwrap_or_else(|error| panic!("a map header does not read: {error}"));
                let mut entries = Map::new();
                while !at_end(decoder, declared, entries.len()) {
                    let key = decoder
                        .string()
                        .unwrap_or_else(|error| panic!("a map key is not text: {error}"));
                    entries.insert(key, read(decoder));
                }
                end_container(decoder, declared);
                Value::Object(entries)
            }
            other => panic!("a response body carries no item of type {other:?}"),
        }
    }

    /// Whether a container that declared `declared` entries (or none, for an indefinite one)
    /// ends here, `read` entries in.
    fn at_end(decoder: &mut Decoder<'_>, declared: Option<u64>, read: usize) -> bool {
        match declared {
            Some(entries) => read as u64 == entries,
            None => matches!(
                decoder
                    .datatype()
                    .unwrap_or_else(|error| panic!("a container ends mid-entry: {error}")),
                Type::Break
            ),
        }
    }

    /// Consume the break that terminates an indefinite-length container.
    fn end_container(decoder: &mut Decoder<'_>, declared: Option<u64>) {
        if declared.is_none() {
            decoder
                .skip()
                .unwrap_or_else(|error| panic!("the break of a container does not read: {error}"));
        }
    }

    let mut decoder = Decoder::new(body);
    read(&mut decoder)
}

/// `held` as a JSON number, which every finite double is.
fn number(held: f64) -> Value {
    serde_json::Number::from_f64(held).map_or(Value::Null, Value::Number)
}

/// Call `operation` over this service's `rpcv2Cbor` protocol with the input `body` names, and
/// answer what the endpoint replied: the operation in the request PATH, the body as CBOR, no
/// `X-Amz-Target`, which is what a client of that protocol sends.
async fn cbor_call(
    router: &MultiServiceRouter,
    lengths: Lengths,
    operation: &str,
    body: &Value,
) -> Answer {
    cbor_call_as(
        router,
        crate::workspace_lifecycle::DEFAULT_ACCESS_KEY_ID,
        lengths,
        operation,
        body,
    )
    .await
}

/// [`cbor_call`] signed with the credential `access_key_id` names, which is what the serving side
/// resolves the calling principal — and so the IAM policies in force on it — from.
///
/// `pub(crate)`: see [`Lengths`].
pub(crate) async fn cbor_call_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    lengths: Lengths,
    operation: &str,
    body: &Value,
) -> Answer {
    // The SigV4 credential scope is the routing signal that names this service's signing
    // name, in either protocol.
    let request = smithy_server_runtime::http::Request::builder()
        .method("POST")
        .uri(format!("/service/{SERVICE_LABEL}/operation/{operation}"))
        .header("host", "workspaces.us-east-1.amazonaws.com")
        .header(SMITHY_PROTOCOL.0, SMITHY_PROTOCOL.1)
        .header("content-type", CBOR_MEDIA_TYPE)
        .header("accept", CBOR_MEDIA_TYPE)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/us-east-1/workspaces/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(cbor_bytes(body, lengths)))
        .expect("a well-formed rpc-v2-cbor request");
    let response = router.dispatch(request).await;
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    let content_type = header("content-type");
    let smithy_protocol = header(SMITHY_PROTOCOL.0);
    let status = response.status().as_u16();
    let body = if response.body().is_empty() {
        Value::Null
    } else {
        decoded_cbor(response.body())
    };
    Answer {
        status,
        content_type,
        smithy_protocol,
        body,
    }
}

/// Assert `answer` is a 200 carrying the framing markers of the protocol that asked for it.
fn served_over_cbor(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case}: the call must be served, got {answer:?}"
    );
    assert_eq!(
        answer.content_type, CBOR_MEDIA_TYPE,
        "case {case}: a CBOR answer is labelled {CBOR_MEDIA_TYPE}, got {answer:?}"
    );
    assert_eq!(
        answer.smithy_protocol, SMITHY_PROTOCOL.1,
        "case {case}: the answer carries the protocol marker, got {answer:?}"
    );
}

#[tokio::test]
async fn the_declared_property_set_travels_over_both_declared_wires() {
    let submitted = every_member();

    for lengths in Lengths::BOTH {
        let case = lengths.case();
        let (router, engine) = emulator_with_engine();
        let bundles = amazon_bundle_ids(&router).await;
        let bundle = bundles[0].clone();

        // The directory is registered over the CBOR wire: both wires write the one store.
        let registration = cbor_call(
            &router,
            lengths,
            "RegisterWorkspaceDirectory",
            &json!({
                "DirectoryId": REGISTERED_DIRECTORY,
                "SubnetIds": ["subnet-11111111", "subnet-22222222"],
            }),
        )
        .await;
        served_over_cbor(case, &registration);
        assert_eq!(
            registration.body["DirectoryId"],
            json!(REGISTERED_DIRECTORY),
            "case {case}: the registration reports the directory it registered, got {:?}",
            registration.body
        );

        // The create, with every declared member, over the same wire.
        let created = cbor_call(
            &router,
            lengths,
            "CreateWorkspaces",
            &json!({ "Workspaces": [element(REGISTERED_DIRECTORY, "probe", &bundle, &submitted)] }),
        )
        .await;
        served_over_cbor(case, &created);
        let pending = created.body["PendingRequests"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: PendingRequests must be a list, got {created:?}"))
            .clone();
        assert_eq!(
            pending.len(),
            1,
            "case {case}: the element must be created, got {created:?}"
        );
        assert_eq!(
            &pending[0]["WorkspaceProperties"],
            &expected(&submitted),
            "case {case}: expected the CBOR answer to report {:?}, got {:?}",
            expected(&submitted),
            pending[0]
        );
        let workspace_id = pending[0]["WorkspaceId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: a minted WorkspaceId, got {created:?}"))
            .to_string();

        // Read back over the OTHER wire: one store, whichever protocol carried the write.
        settle(&engine);
        let described = describe_one(&router, &workspace_id).await;
        assert_eq!(
            &described["WorkspaceProperties"],
            &expected(&submitted),
            "case {case}: expected the awsJson1_1 answer to report {:?}, got {described:?}",
            expected(&submitted)
        );

        // And over the CBOR wire, which reports the same WorkSpace.
        let cbor_described = cbor_call(
            &router,
            lengths,
            "DescribeWorkspaces",
            &json!({ "WorkspaceIds": [&workspace_id] }),
        )
        .await;
        served_over_cbor(case, &cbor_described);
        let reported = cbor_described.body["Workspaces"]
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {case}: Workspaces must be a list, got {cbor_described:?}")
            })
            .clone();
        assert_eq!(
            reported.len(),
            1,
            "case {case}: exactly that WorkSpace is reported, got {cbor_described:?}"
        );
        assert_eq!(
            reported[0], described,
            "case {case}: both wires report the same WorkSpace, CBOR {:?} against awsJson1_1 \
             {described:?}",
            reported[0]
        );
    }
}

#[tokio::test]
async fn a_refusal_is_the_same_class_and_sentence_over_both_declared_wires() {
    // A call this operation REFUSES: two filters at once. `DescribeWorkspaces` documents
    // "You can filter the results by using the bundle identifier, directory identifier, or
    // owner, but you can specify only one filter at a time", and `WorkspaceIds` adds "You
    // cannot combine this parameter with any other filter" — so the pair is refused whichever
    // wire carries it, with the modelled error of that class.
    let two_filters = json!({
        "WorkspaceIds": ["ws-0123456789"],
        "DirectoryId": REGISTERED_DIRECTORY,
    });
    /// The error the model declares for a parameter combination it does not allow
    /// (`smithy_query(query="operation", operation="DescribeWorkspaces")` lists it; its
    /// `httpError` is 400 and it carries the text in `message`).
    const REFUSAL_CODE: &str = "InvalidParameterValuesException";
    /// The sentence that class carries, built from the members the request named.
    const REFUSAL_SENTENCE: &str =
        "Only one filter can be specified at a time, but WorkspaceIds, DirectoryId were \
         specified.";

    let (router, _engine) = emulator_with_engine();
    let (json_status, json_body) = call(&router, "DescribeWorkspaces", &two_filters).await;
    assert_eq!(
        json_status, 400,
        "awsJson1_1: the combination must be refused, got {json_status} with {json_body:?}"
    );
    assert_eq!(
        error_code(&json_body),
        REFUSAL_CODE,
        "awsJson1_1: expected {REFUSAL_CODE}, got {json_body:?}"
    );
    assert_eq!(
        json_body["message"].as_str(),
        Some(REFUSAL_SENTENCE),
        "awsJson1_1: expected the refusal to read {REFUSAL_SENTENCE:?}, got {json_body:?}"
    );

    for lengths in Lengths::BOTH {
        let case = lengths.case();
        let answer = cbor_call(&router, lengths, "DescribeWorkspaces", &two_filters).await;
        // Each half asserted on its own first, so the case fails if either wire stops
        // refusing rather than comparing one silence against another.
        assert_eq!(
            answer.status, 400,
            "case {case}: the combination must be refused on this wire too, got {answer:?}"
        );
        assert_eq!(
            error_code(&answer.body),
            REFUSAL_CODE,
            "case {case}: expected {REFUSAL_CODE}, got {answer:?}"
        );
        assert_eq!(
            answer.body["message"].as_str(),
            Some(REFUSAL_SENTENCE),
            "case {case}: expected the refusal to read {REFUSAL_SENTENCE:?}, got {answer:?}"
        );
        // And the two wires agree, which is the rule under test.
        assert_eq!(
            answer.status, json_status,
            "case {case}: both wires answer the same status, awsJson1_1 {json_status} against \
             {answer:?}"
        );
        assert_eq!(
            error_code(&answer.body),
            error_code(&json_body),
            "case {case}: both wires answer the same class, awsJson1_1 {json_body:?} against \
             {answer:?}"
        );
        assert_eq!(
            answer.body["message"], json_body["message"],
            "case {case}: both wires answer the same sentence, awsJson1_1 {json_body:?} against \
             {answer:?}"
        );
    }
}

/// The `TypeId` of the type `value` is of, so a case names a type it reaches through a
/// FIELD rather than only through a path spelled out in the suite.
fn type_id_of<T: 'static>(_value: &T) -> TypeId {
    TypeId::of::<T>()
}

/// The union of the member names the two models declare for the properties shape: the
/// snapshot's own list and the overlay's restatement of it with the member it adds.
///
/// This is the member set the ONE declaration of the shape carries, and so the set a
/// request can submit and read back. Taken from the model documents rather than written
/// out, so a refreshed snapshot that declares another member widens the set here.
fn declared_member_union() -> BTreeSet<String> {
    // The snapshot half through the helper this suite already reads it with; the overlay
    // half the same way, from its own document.
    let overlay_members = model_shapes(OVERLAY)[PROPERTIES_SHAPE]["members"]
        .as_object()
        .unwrap_or_else(|| panic!("the overlay must declare {PROPERTIES_SHAPE} with members"))
        .keys()
        .cloned()
        .collect::<Vec<String>>();
    snapshot_property_members()
        .keys()
        .cloned()
        .chain(overlay_members)
        .collect()
}

/// One value for every member of [`declared_member_union`], as a row submitted ALONE.
///
/// Source: the member list of `com.amazonaws.workspaces#WorkspaceProperties` in the two
/// models this crate reads — `smithy_query(query="shape", shape="WorkspaceProperties")` for
/// the snapshot's own members and `smithy-model/local-additions.json` for the one it adds.
/// The rows are checked against that union in
/// [`each_declared_member_rides_alone_through_a_create_and_a_describe`], so a refreshed
/// snapshot with another member fails there rather than leaving it undriven.
///
/// Where a member targets an enum the value is the LAST entry of that enum's own catalogue
/// — including one the refreshed snapshot added (`WINDOWS_SERVER_2025`) and none a recording
/// of this service cites — so the rows are not one recorded request restated. The auto-stop
/// timeout is one of the 60-minute intervals its member documents; `RecycleMode` is an open
/// string, so its value is simply one a request may carry.
fn one_value_per_member() -> Vec<(&'static str, Value)> {
    fn last(catalogue: &[&'static str]) -> &'static str {
        catalogue
            .last()
            .copied()
            .expect("every enum catalogue the model renders has values")
    }

    vec![
        ("RunningMode", json!(last(RUNNING_MODE_VALUES))),
        ("RunningModeAutoStopTimeoutInMinutes", json!(120)),
        ("RootVolumeSizeGib", json!(175)),
        ("UserVolumeSizeGib", json!(50)),
        ("ComputeTypeName", json!(last(COMPUTE_VALUES))),
        ("Protocols", json!([last(PROTOCOL_VALUES)])),
        (
            "OperatingSystemName",
            json!(last(OPERATING_SYSTEM_NAME_VALUES)),
        ),
        (
            "GlobalAccelerator",
            json!({
                "Mode": last(A_G_A_MODE_FOR_WORK_SPACE_ENUM_VALUES),
                "PreferredProtocol": last(A_G_A_PREFERRED_PROTOCOL_FOR_WORK_SPACE_VALUES),
            }),
        ),
        // The off value of a boolean member: a submitted `false` is a value, not an
        // omission, so it must come back as one.
        ("NestedVirtualizationEnabled", json!(false)),
        (LOCAL_MEMBER, json!("recycle-on-logoff")),
    ]
}

#[test]
fn the_properties_shape_is_one_type_whichever_module_path_reaches_it() {
    // The rule: this crate declares the properties shape ONCE — from the overlay model,
    // because the snapshot declares neither the member AWS answers with nor its shape — and
    // every module rendered against the snapshot resolves THAT declaration through
    // `types/mod.rs`. A model refresh renders the shape back into the `@generated`
    // `shared_types.rs` carrying the overlay's member, which cannot compile in a module
    // generated against the snapshot alone, so what stands there is a re-export of the one
    // declaration (`smithy-model/LOCAL-ADDITIONS.md`). Were a second declaration to stand
    // there instead, the shapes rendered from the snapshot would reach a type without the
    // member and every request carrying it would silently lose it.
    let request = WorkspaceRequest {
        workspace_properties: Some(PropertiesThroughTypes {
            // Reached through the GENERATED namespace: this field exists only if that path
            // resolves the declaration the overlay is read for.
            recycle_mode: Some("ENABLED".to_string()),
            ..PropertiesThroughTypes::default()
        }),
        ..WorkspaceRequest::default()
    };
    let through_field = request
        .workspace_properties
        .as_ref()
        .expect("the request was built with its properties");
    assert_eq!(
        through_field.recycle_mode.as_deref(),
        Some("ENABLED"),
        "the locally declared member must be readable through the generated shape, got {:?}",
        through_field.recycle_mode
    );

    let declared = TypeId::of::<PropertiesAsDeclared>();
    let rows: Vec<(&str, TypeId)> = vec![
        (
            "the generated namespace every module rendered from the snapshot imports",
            TypeId::of::<PropertiesThroughTypes>(),
        ),
        (
            "the properties member of the generated `WorkspaceRequest`",
            type_id_of(through_field),
        ),
    ];
    for (case, reached) in rows {
        assert_eq!(
            reached, declared,
            "case {case}: must reach the ONE declaration of the shape \
             ({}), got a second type ({})",
            std::any::type_name::<PropertiesAsDeclared>(),
            std::any::type_name::<PropertiesThroughTypes>()
        );
    }
    assert!(
        std::any::type_name::<PropertiesThroughTypes>().contains("workspace_properties_types"),
        "the declaration reached through the generated namespace must be the one rendered from \
         the overlay, got {}",
        std::any::type_name::<PropertiesThroughTypes>()
    );
}

#[tokio::test]
async fn each_declared_member_rides_alone_through_a_create_and_a_describe() {
    // The rule over the SET of members: every member the declaration carries is parsed,
    // persisted and reported on its own — a member is not carried only when it rides beside
    // the others. The set is the union the two models declare, so a member the snapshot adds
    // is driven here as soon as it is declared.
    let union = declared_member_union();
    let rows = one_value_per_member();
    let covered: BTreeSet<String> = rows
        .iter()
        .map(|(member, _)| (*member).to_string())
        .collect();
    assert_eq!(
        covered, union,
        "every declared member needs a row of its own: expected {union:?}, got {covered:?}"
    );

    let (router, engine) = emulator_with_engine();
    let bundles = amazon_bundle_ids(&router).await;
    let bundle = bundles
        .last()
        .expect("the Amazon catalog holds bundles")
        .clone();
    register_directory(&router, REGISTERED_DIRECTORY).await;

    for (index, (member, value)) in rows.into_iter().enumerate() {
        let submitted = json!({ member: value });
        // One user per row: a directory user holds at most one WorkSpace.
        let user_name = format!("alone{index}");

        // The echo of a refused element reports the properties it was submitted with.
        let refused = element(UNREGISTERED_DIRECTORY, &user_name, &bundle, &submitted);
        let (failed, pending) = submit_one(&router, &refused).await;
        assert!(
            pending.is_empty(),
            "case {member}: nothing may be created for a refused element, got {pending:?}"
        );
        assert_eq!(
            failed.len(),
            1,
            "case {member}: the unsatisfiable element gets its own entry, got {failed:?}"
        );
        let echoed = &failed[0]["WorkspaceRequest"]["WorkspaceProperties"];
        assert_eq!(
            echoed,
            &expected(&submitted),
            "case {member}: expected the echo to carry {:?}, got {echoed:?}",
            expected(&submitted)
        );

        // And an accepted element persists them, for the create's own answer and for the
        // reader a client comes back with later.
        let accepted = element(REGISTERED_DIRECTORY, &user_name, &bundle, &submitted);
        let (failed, pending) = submit_one(&router, &accepted).await;
        assert!(
            failed.is_empty(),
            "case {member}: a satisfiable element must not fail, got {failed:?}"
        );
        assert_eq!(
            pending.len(),
            1,
            "case {member}: the element must be created, got {pending:?}"
        );
        assert_eq!(
            &pending[0]["WorkspaceProperties"],
            &expected(&submitted),
            "case {member}: expected PendingRequests to report {:?}, got {:?}",
            expected(&submitted),
            pending[0]
        );
        let workspace_id = pending[0]["WorkspaceId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {member}: a minted WorkspaceId, got {pending:?}"))
            .to_string();
        settle(&engine);
        let described = describe_one(&router, &workspace_id).await;
        assert_eq!(
            &described["WorkspaceProperties"],
            &expected(&submitted),
            "case {member}: expected DescribeWorkspaces to report {:?}, got {described:?}",
            expected(&submitted)
        );
    }
}
