// SPDX-License-Identifier: CC0-1.0

//! What a wire test cannot see about the gate beside this file: that the members it reads an
//! identifier from are EXACTLY the members this model binds one to, read off the model rather
//! than off a second hand-written list, and that each identifier form is placed in the resource
//! type its ARN names.
//!
//! The decision itself, end to end over the wire, is pinned by this crate's integration suites:
//! `tests/all/resource_tags.rs` (a grant scoped to one resource's ARN, and a grant conditioned on
//! a tag) and `tests/all/available_management_cidr_ranges.rs` (an action that authorizes against
//! no resource).

use super::*;

/// This service's Smithy model, as it ships beside this crate. Read at test time rather than
/// embedded: it is JSON no non-test build needs.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-workspaces-workspacesservice.json"
);

/// The shapes this model declares an identifier of one of its own resources as — each a string
/// whose pattern fixes the identifier's form (`smithy_query(query="shape",
/// shape="IpGroupId,WorkspaceId,ConnectionAliasId,DirectoryId,BundleId,WorkspaceImageId,WorkspacesPoolId")`).
const IDENTIFIER_SHAPES: &[&str] = &[
    "com.amazonaws.workspaces#BundleId",
    "com.amazonaws.workspaces#ConnectionAliasId",
    "com.amazonaws.workspaces#DirectoryId",
    "com.amazonaws.workspaces#IpGroupId",
    "com.amazonaws.workspaces#WorkspaceId",
    "com.amazonaws.workspaces#WorkspaceImageId",
    "com.amazonaws.workspaces#WorkspacesPoolId",
];

/// This service's model as a document.
fn model() -> ::serde_json::Value {
    let model = ::std::fs::read_to_string(MODEL_PATH)
        .expect("the model that generated this crate ships beside it");
    ::serde_json::from_str(&model).expect("the model that generated this crate is JSON")
}

/// Whether `target` is an identifier shape, or a collection whose elements are: a member
/// carrying a LIST of identifiers names resources exactly as one carrying a single identifier
/// does.
fn names_identifier(
    target: &str,
    shapes: &::serde_json::Map<String, ::serde_json::Value>,
    seen: &mut ::std::collections::BTreeSet<String>,
) -> bool {
    if IDENTIFIER_SHAPES.contains(&target) {
        return true;
    }
    if !seen.insert(target.to_string()) {
        return false;
    }
    ["member", "value"].iter().any(|key| {
        shapes
            .get(target)
            .and_then(|shape| shape[*key]["target"].as_str())
            .is_some_and(|inner| names_identifier(inner, shapes, seen))
    })
}

/// Every shape an operation's INPUT reaches, so the check below is about the members a REQUEST
/// can carry and not about the ones a response reports.
fn input_shapes(
    shapes: &::serde_json::Map<String, ::serde_json::Value>,
) -> ::std::collections::BTreeSet<String> {
    let mut reached: ::std::collections::BTreeSet<String> = ::std::collections::BTreeSet::new();
    let mut pending: Vec<String> = shapes
        .iter()
        .filter(|(_, shape)| shape["type"] == "operation")
        .filter_map(|(_, shape)| shape["input"]["target"].as_str().map(str::to_string))
        .collect();
    while let Some(shape_id) = pending.pop() {
        if !reached.insert(shape_id.clone()) {
            continue;
        }
        let Some(shape) = shapes.get(&shape_id) else {
            continue;
        };
        if let Some(members) = shape["members"].as_object() {
            pending.extend(
                members
                    .values()
                    .filter_map(|member| member["target"].as_str().map(str::to_string)),
            );
        }
        for key in ["member", "value"] {
            if let Some(target) = shape[key]["target"].as_str() {
                pending.push(target.to_string());
            }
        }
    }
    reached
}

/// RULE held to the model: every member a REQUEST of this service can carry an identifier of one
/// of its resources at is a member the gate reads that identifier from, so a grant scoped to a
/// resource's ARN is decided for every call that addresses it — and a member that starts naming a
/// resource later fails here instead of being served unjudged.
#[test]
fn every_modelled_identifier_member_is_read_for_its_resource() {
    let model = model();
    let shapes = model["shapes"]
        .as_object()
        .expect("a Smithy model declares shapes")
        .clone();
    let inputs = input_shapes(&shapes);
    let mut unread: Vec<String> = Vec::new();
    for shape_id in &inputs {
        let Some(members) = shapes.get(shape_id).and_then(|shape| shape["members"].as_object())
        else {
            continue;
        };
        for (member, definition) in members {
            let Some(target) = definition["target"].as_str() else {
                continue;
            };
            if !names_identifier(target, &shapes, &mut ::std::collections::BTreeSet::new()) {
                continue;
            }
            if !IDENTIFIER_MEMBERS.contains(&member.as_str()) {
                unread.push(format!("{shape_id}${member}"));
            }
        }
    }
    unread.sort();
    unread.dedup();
    assert!(
        unread.is_empty(),
        "case the model's surface: every input member naming one of this service's resources \
         must be read by the gate, but IDENTIFIER_MEMBERS covers none of {unread:?}"
    );

    // And the other way round: every member the gate reads is a member this model declares, so
    // the list names no member the wire can never carry.
    let declared: ::std::collections::BTreeSet<&str> = shapes
        .values()
        .filter_map(|shape| shape["members"].as_object())
        .flat_map(::serde_json::Map::keys)
        .map(String::as_str)
        .collect();
    let undeclared: Vec<&&str> = IDENTIFIER_MEMBERS
        .iter()
        .filter(|member| !declared.contains(*member))
        .collect();
    assert!(
        undeclared.is_empty(),
        "case the model's surface: the gate reads only members this model declares, but it names \
         {undeclared:?}"
    );
}

/// RULE: an identifier is placed in the resource type its own form names, and a value whose form
/// names no class of this service places in none.
///
/// The rows are the identifier forms the model's shapes fix, one per resource type, plus values
/// that carry no such form at all — including one that is a PREFIX of a form and one the store
/// would refuse.
#[test]
fn each_identifier_form_names_its_resource_type() {
    // (case, the identifier, the resource type a WorkSpaces ARN names it by)
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "an IP access control group",
            "wsipg-0123456789",
            Some("workspaceipgroup"),
        ),
        (
            "a connection alias",
            "wsca-0123456789",
            Some("connectionalias"),
        ),
        ("a WorkSpace", "ws-0123456789", Some("workspace")),
        ("a custom bundle", "wsb-0123456789", Some("workspacebundle")),
        ("an image", "wsi-0123456789", Some("workspaceimage")),
        ("a pool", "wspool-012345678", Some("workspacespool")),
        ("a directory", "d-0123456789", Some("directory")),
        (
            "a WorkSpaces-managed directory",
            "wsd-0123456789",
            Some("directory"),
        ),
        ("a value of no resource class", "not-a-resource", None),
        ("an empty value", "", None),
        ("a bare identifier prefix", "w", None),
    ];
    for (case, identifier, expected) in rows {
        let placed = resource_type_of(identifier);
        assert_eq!(
            placed, *expected,
            "case {case:?}: expected {identifier:?} to name {expected:?}, got {placed:?}"
        );
    }
}

/// RULE: the refusal names the principal, the action, the resource the request addressed when it
/// addressed one, and which of IAM's rules withheld the grant — and it names NO resource for an
/// action that authorizes against none, there being nothing to name in it.
#[test]
fn the_refusal_names_the_principal_the_action_and_the_resource() {
    let caller = Caller {
        arn: format!(
            "arn:aws:sts::{}:assumed-role/operator/session",
            ::engine::emulator_account_id()
        ),
        ..Caller::default()
    };
    let group = ::emulator_server::emulator_arn(
        ACTION_PREFIX,
        "us-east-1",
        "workspaceipgroup/wsipg-0123456789",
    );
    // (case, the action, the resource the request addressed, the clause the sentence carries)
    let rows: Vec<(&str, String, Option<String>, String)> = vec![
        (
            "an action addressing a resource of this service",
            action_for("CreateTags"),
            Some(group.clone()),
            format!(" on resource: {group}"),
        ),
        (
            "an action that authorizes against no resource",
            action_for("ListAvailableManagementCidrRanges"),
            None,
            String::new(),
        ),
    ];
    for (case, action, resource, clause) in rows {
        for reason in [
            iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
            iam::no_identity_policy_allows(&action),
        ] {
            let denied = refused(&caller, &action, resource.as_deref(), &reason);
            assert_eq!(
                denied.message(),
                format!(
                    "User: {} is not authorized to perform: {action}{clause} {reason}",
                    caller.arn
                ),
                "case {case:?}: expected IAM's wording, got {:?}",
                denied.message()
            );
        }
    }
}

/// RULE: the action a request is judged under is `workspaces:<OperationName>`, so one statement
/// scoped to this service's actions covers every operation of it and nothing outside it.
#[test]
fn the_action_asked_about_carries_this_services_prefix() {
    let document = r#"{"Statement":[{"Effect":"Allow","Action":"workspaces:*","Resource":"*"}]}"#;
    let documents = iam::prepare_documents(&[document.to_string()]);
    for operation in [
        "CreateTags",
        "DeleteTags",
        "DescribeTags",
        "CreateIpGroup",
        "ListAvailableManagementCidrRanges",
        "TerminateWorkspaces",
    ] {
        let action = action_for(operation);
        let reached = iam::identity_decision_prepared(
            &documents,
            &iam::Request::new(&action, EVERY_RESOURCE, &[]),
        );
        assert_eq!(
            reached,
            Decision::Allowed,
            "case {operation:?}: expected workspaces:* to allow {action}, got {reached:?}"
        );
    }
    let outside = iam::identity_decision_prepared(
        &documents,
        &iam::Request::new("workspaces-web:ListPortals", EVERY_RESOURCE, &[]),
    );
    assert_eq!(
        outside,
        Decision::NotStated,
        "case \"another service\": expected workspaces:* to grant nothing outside this service, \
         got {outside:?}"
    );
}
