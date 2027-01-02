// SPDX-License-Identifier: CC0-1.0

//! What `UpdateChangeSet` drops from a change set, and what it refuses.
//!
//! The rule, from the operation's own doc: it "Drops operations from a change set that
//! is held for curator review. Returns the updated change set." So an edit names items
//! of ONE change set — "copied unchanged from `ListChangeSetOperations`" — and the call
//! leaves that change set holding every item the request did not name, reporting the
//! version the edit created: `changeSetVersion` "increases on each edit and each status
//! change", and "the edit applies only if it's still the latest version. Otherwise, the
//! request fails with `ConflictException`". An edit is open only while the change set is
//! held for review ("While the change set is PENDING, you can remove operations from it
//! with `UpdateChangeSet`"), and never on an `ACL_RESTRICTED` change set, whose content
//! "can't be edited". Everything the edit answers is read back through `GetChangeSet` and
//! `ListChangeSetOperations`, which project the SAME stored record, so the three can
//! never disagree.
//!
//! The rows differ along what the rules generalise over: which member of
//! `ChangeSetOperation` a dropped item sets, whether it names a node or an edge, how
//! many items one edit drops (none and all included), the form the request addresses the
//! agent context in, the status the change set stands in, the version the request
//! presents, and the access control its content is readable under.
//!
//! A change set standing in a status no sequence of calls reaches — one a curator or a
//! failed apply would leave behind — is seeded through the same accessor the handlers
//! read, so every value `ChangeSetStatus` admits is covered rather than only the two a
//! create produces.

use std::collections::{BTreeMap, HashMap};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    AccessControlConfig, AccessControlEntry, AnyValue, ChangeSetOperation, CreateAgentContextInput,
    CreateAgentContextOutput, CreateChangeSetInput, CreateChangeSetOutput,
    CreateCurationPolicyInput, CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, DeleteOperation, EdgeIdentifier, Entity, GetChangeSetInput,
    GetChangeSetOutput, ListChangeSetOperationsInput, ListChangeSetOperationsOutput, PutOperation,
    UpdateChangeSetInput, UpdateChangeSetOutput, UpdateOperation, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    CREATE_CHANGE_SET_INPUT_SCHEMA, CREATE_CURATION_POLICY_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA, GET_CHANGE_SET_INPUT_SCHEMA,
    LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA, UPDATE_CHANGE_SET_INPUT_SCHEMA,
};

use crate::context_wire::{
    expected_agent_context_arn, mapping, wire_instant, Wire, POLICY_DOCUMENT, SUCCESS,
};

/// `ChangeSetStatus`: "Held for review as a curation proposal. While the change set is
/// PENDING, you can remove operations from it with UpdateChangeSet."
const PENDING: &str = "PENDING";

/// `ChangeSetStatus`: "AWS Context applied the change set. This status is final."
const PUBLISHED: &str = "PUBLISHED";

/// Every value `ChangeSetStatus` admits in which a change set is NOT held for review, so
/// an edit of it is refused.
///
/// Source: `smithy_query(query="shape", shape="ChangeSetStatus")` — `values: [DRAFT,
/// PENDING, AUTHORIZED, SUPPRESSED, PUBLISHED, FAILED]`.
const STATUSES_THAT_HOLD_NO_EDIT: &[&str] = &["DRAFT", "AUTHORIZED", "SUPPRESSED", "FAILED"];

/// `AccessControl`: "Every caller can read the content."
const NO_ACL: &str = "NO_ACL";

/// `AccessControl`: "Only an allowed end user can read the content (its operations), and
/// the change set can't be edited."
const ACL_RESTRICTED: &str = "ACL_RESTRICTED";

/// The `Activity` a change set a `CreateChangeSet` call made carries: "one that a
/// CreateChangeSet call makes carries DIRECT_MODIFICATION".
const DIRECT_MODIFICATION: &str = "DIRECT_MODIFICATION";

/// The `changeSetVersion` a created change set stands at, from
/// `ChangeSetVersionInteger`'s own `@range(min: 1)`: "1 when the change set is created,
/// then one more for each new version."
const FIRST_VERSION: i32 = 1;

/// An `AgentContextIdentifier` satisfying the member's pattern that names no agent
/// context of this account.
const ABSENT_AGENT_CONTEXT: &str = "ac-11111111111111111111111111111111";

/// A `ChangeSetId` satisfying the member's pattern that names no change set of this
/// account.
const ABSENT_CHANGE_SET: &str = "cs-11111111111111111111111111111111";

/// What a caller without an allowed end-user identity is told when it reaches for an
/// `ACL_RESTRICTED` change set's content, as the modelled error states the condition.
const CONTENT_RESTRICTED: &str = "You don't have sufficient access to perform this \
     operation. Verify that you have permission to perform the operation on the resource.";

/// What an edit whose view of the change set is no longer the current one is refused with:
/// the version it presents is not the one the change set stands at, or an item it names is
/// one the change set no longer holds.
///
/// Source: the model's own example of this operation's `ConflictException`
/// (`smithy.api#examples` on `com.amazonaws.context#UpdateChangeSet`, "Update a change set
/// with a stale version, which fails with ConflictException").
fn changed_since_read(change_set_id: &str) -> String {
    format!(
        "ChangeSet {change_set_id} changed since it was read. Read it again with GetChangeSet \
         for its current changeSetVersion and review it again."
    )
}

/// What an edit of a change set that is no longer held for review is refused with.
fn no_longer_editable(change_set_id: &str, status: &str) -> String {
    format!("ChangeSet {change_set_id} is {status} and can no longer be edited.")
}

/// What an edit that would drop the node put an edge of the same change set names as an
/// endpoint is refused with.
fn edge_needs_endpoint(change_set_id: &str, node_id: &str) -> String {
    format!(
        "Node {node_id} cannot be removed while ChangeSet {change_set_id} holds an edge that \
         names it. Remove the edge in the same request."
    )
}

/// One reported instant as the whole second and the sub-second part it carried, rather
/// than as one floating-point number, so a comparison of two of them is their order and not
/// a rounding of it.
///
/// Two instants ONE published instant apart are compared off the BYTES the response carried
/// ([`wire_instant`]) instead: a decoder that reads the wire's binary64 epoch seconds back
/// into a timestamp quotes it to the whole millisecond it falls in, which cannot tell two
/// instants one millisecond apart apart.
fn instant(at: ::aws_smithy_types::DateTime) -> (i64, u32) {
    (at.secs(), at.subsec_nanos())
}

/// A property map, written as the pairs an item carries.
fn properties(pairs: &[(&str, &str)]) -> HashMap<String, AnyValue> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), AnyValue::stringValue(value.to_string())))
        .collect()
}

/// A `put` of a NODE: "A node needs no `entity`", and it "requires `nodeType`".
fn put_node(node_type: &str, name: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: None,
        properties: properties(&[("nodeType", node_type), ("nodeName", name)]),
    })
}

/// A `put` of a CONCEPT node, which records its own id under `conceptId`: the node type's
/// own name, lowerCamelCased, then `Id`.
fn concept_node(concept_id: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: None,
        properties: properties(&[("nodeType", CONCEPT_NODE_TYPE), ("conceptId", concept_id)]),
    })
}

/// The ID AWS Context builds for [`concept_node`]: "the `<kind>:<identity>` form", the kind
/// being the node type's own name in lower case and the identity the id its type names.
fn concept_node_id(concept_id: &str) -> String {
    format!("concept:{concept_id}")
}

/// A node type written the way this API qualifies one, whose own name is its last segment.
const CONCEPT_NODE_TYPE: &str = "AWS::CONTEXT::CONCEPT";

/// A `put` of an EDGE: "Names the edge to write in `entity.edgeId`", with its type in
/// `properties.edgeType`.
fn put_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: Some(Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        })),
        properties: properties(&[("edgeType", edge_type)]),
    })
}

/// An `update` of a node, which "merges into the stored node".
fn update_node(node_id: &str, pairs: &[(&str, &str)]) -> ChangeSetOperation {
    ChangeSetOperation::Update(UpdateOperation {
        entity: Entity::nodeId(node_id.to_string()),
        properties: properties(pairs),
    })
}

/// An `update` of an edge, whose keys "mean what they mean on `PutOperation`".
fn update_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Update(UpdateOperation {
        entity: Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        }),
        properties: properties(&[("edgeType", edge_type)]),
    })
}

/// A `delete` of a node, whose `properties` the service "ignores … on input".
fn delete_node(node_id: &str) -> ChangeSetOperation {
    ChangeSetOperation::Delete(DeleteOperation {
        entity: Entity::nodeId(node_id.to_string()),
        properties: None,
    })
}

/// A `delete` of an edge, which "requires `edgeType`, which with the two node IDs names
/// the edge".
fn delete_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Delete(DeleteOperation {
        entity: Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        }),
        properties: Some(properties(&[("edgeType", edge_type)])),
    })
}

/// One item of every kind the union admits, over both kinds of entity — each naming a
/// DIFFERENT entity, since "a change set can name each node or edge once".
fn every_kind_of_item() -> Vec<ChangeSetOperation> {
    vec![
        put_node("concept", "active-customer"),
        put_edge("concept:a", "concept:b", "RELATES_TO"),
        update_node("concept:a", &[("summary", "churn risk")]),
        update_edge("concept:a", "concept:c", "RELATES_TO"),
        delete_node("concept:c"),
        delete_edge("concept:c", "concept:d", "RELATES_TO"),
    ]
}

/// `count` node puts, each naming a different node.
fn node_puts(count: usize) -> Vec<ChangeSetOperation> {
    (0..count)
        .map(|index| put_node("concept", &format!("concept-{index}")))
        .collect()
}

/// An `accessControlConfig` carrying `entries`, or one carrying no list at all.
fn access_control(entries: Option<Vec<(&str, &str)>>) -> AccessControlConfig {
    AccessControlConfig {
        access_control_list: entries.map(|entries| {
            entries
                .into_iter()
                .map(|(access, principal_id)| AccessControlEntry {
                    access: access.to_string(),
                    principal_id: principal_id.to_string(),
                    principal_type: (principal_id != "*").then(|| "USER".to_string()),
                })
                .collect()
        }),
    }
}

/// One item as a value two reads of it can be compared by: which member of the union it
/// sets, the entity it names, and its properties in key order (a property map's own
/// iteration order says nothing about the item).
fn rendered(operation: &ChangeSetOperation) -> String {
    let (kind, entity, properties) = match operation {
        ChangeSetOperation::Put(put) => (
            "put",
            put.entity.as_ref().map(entity_text),
            Some(&put.properties),
        ),
        ChangeSetOperation::Update(update) => (
            "update",
            Some(entity_text(&update.entity)),
            Some(&update.properties),
        ),
        ChangeSetOperation::Delete(delete) => (
            "delete",
            Some(entity_text(&delete.entity)),
            delete.properties.as_ref(),
        ),
    };
    let ordered: BTreeMap<&str, String> = properties
        .map(|properties| {
            properties
                .iter()
                .map(|(key, value)| (key.as_str(), format!("{value:?}")))
                .collect()
        })
        .unwrap_or_default();
    format!("{kind}|{entity:?}|{ordered:?}")
}

/// The entity one item names.
fn entity_text(entity: &Entity) -> String {
    match entity {
        Entity::nodeId(node_id) => format!("node={node_id}"),
        Entity::edgeId(edge) => format!("edge={}->{}", edge.from, edge.to),
    }
}

/// What a read reports for the items a change set holds: every item as it was written,
/// each node put under "a placeholder of the form `~operations/<index>`" naming its
/// position in the change set — which an edit renumbers, because it is the position in
/// the change set's own list.
fn expected(held: &[ChangeSetOperation]) -> Vec<String> {
    held.iter()
        .enumerate()
        .map(|(index, operation)| match operation {
            ChangeSetOperation::Put(put) if !matches!(put.entity, Some(Entity::edgeId(_))) => {
                rendered(&ChangeSetOperation::Put(PutOperation {
                    entity: Some(Entity::nodeId(format!("~operations/{index}"))),
                    properties: put.properties.clone(),
                }))
            }
            reported => rendered(reported),
        })
        .collect()
}

/// A curation policy this account holds with a published version, which is the one "the
/// agent contexts associated with it enforce" — so a change to such an agent context is
/// held for review rather than applied.
async fn enforced_curation_policy(wire: &Wire, case: &str, name: &str) -> String {
    let created: CreateCurationPolicyOutput = wire
        .served(
            case,
            "CreateCurationPolicy",
            CREATE_CURATION_POLICY_INPUT_SCHEMA,
            &CreateCurationPolicyInput {
                name: name.to_string(),
                policy_document: POLICY_DOCUMENT.to_string(),
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    let _: CreateCurationPolicyVersionOutput = wire
        .served(
            case,
            "CreateCurationPolicyVersion",
            CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
            &CreateCurationPolicyVersionInput {
                curation_policy_id: created.id.clone(),
                revision_id: created.revision_id.clone(),
                client_token: None,
            },
            SUCCESS,
        )
        .await;
    created.id
}

/// An agent context this account holds, enforcing the curation policies
/// `curation_policy_ids` names.
async fn agent_context(
    wire: &Wire,
    case: &str,
    name: &str,
    curation_policy_ids: Option<Vec<String>>,
) -> String {
    let connection = wire.create_connection(case, &format!("{name}-source")).await;
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some(name.to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                curation_policy_ids,
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    created.id
}

/// A change set this account holds, written over the same wire with `operations` and
/// `access_control_config`.
async fn write(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    operations: Vec<ChangeSetOperation>,
    access_control_config: Option<AccessControlConfig>,
) -> CreateChangeSetOutput {
    wire.served(
        case,
        "CreateChangeSet",
        CREATE_CHANGE_SET_INPUT_SCHEMA,
        &CreateChangeSetInput {
            agent_context_id: agent_context_id.to_string(),
            operations,
            access_control_config,
            ..Default::default()
        },
        SUCCESS,
    )
    .await
}

/// A change set HELD for curator review: one written to an agent context that enforces a
/// curation policy, which the create must report as PENDING.
async fn held_change_set(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    operations: Vec<ChangeSetOperation>,
    access_control_config: Option<AccessControlConfig>,
) -> CreateChangeSetOutput {
    let created = write(
        wire,
        case,
        agent_context_id,
        operations,
        access_control_config,
    )
    .await;
    assert_eq!(
        created.status, PENDING,
        "case {case:?}: a change set an enforced curation policy holds reads {PENDING}, got {:?}",
        created.status
    );
    created
}

/// `GetChangeSet` on one change set, which must be served.
async fn read(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
) -> GetChangeSetOutput {
    read_answered(wire, case, agent_context_id, change_set_id).await.1
}

/// The same read, with the BYTES it answered with beside the decoded output: an instant one
/// published instant after another is told from it on the WIRE rather than through a
/// decoder ([`instant`]).
async fn read_answered(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
) -> (bytes::Bytes, GetChangeSetOutput) {
    wire.answered(
        case,
        "GetChangeSet",
        GET_CHANGE_SET_INPUT_SCHEMA,
        &GetChangeSetInput {
            agent_context_id: agent_context_id.to_string(),
            change_set_id: change_set_id.to_string(),
        },
        SUCCESS,
    )
    .await
}

/// The items one change set holds, as `ListChangeSetOperations` reports them — the read
/// an edit's `operationsToRemove` is "copied unchanged from".
///
/// Every case here writes fewer items than one page holds, so the answer is the whole
/// content and a token would mean the read disagreed about that.
async fn listed(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
) -> Vec<ChangeSetOperation> {
    let answered: ListChangeSetOperationsOutput = wire
        .served(
            case,
            "ListChangeSetOperations",
            LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA,
            &ListChangeSetOperationsInput {
                agent_context_id: agent_context_id.to_string(),
                change_set_id: change_set_id.to_string(),
                max_results: None,
                next_token: None,
            },
            SUCCESS,
        )
        .await;
    assert!(
        answered.next_token.is_none(),
        "case {case:?}: the change set holds fewer items than one page, got a token {:?}",
        answered.next_token
    );
    answered.items
}

/// The items one change set holds, each rendered as a value two reads of it can be
/// compared by: what an edit left behind, read back through the only read that returns a
/// change set's content.
async fn held_items(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    change_set_id: &str,
) -> Vec<String> {
    listed(wire, case, agent_context_id, change_set_id)
        .await
        .iter()
        .map(rendered)
        .collect()
}

/// An `UpdateChangeSet` request over one change set.
fn edit(
    agent_context_id: &str,
    change_set_id: &str,
    change_set_version: i32,
    operations_to_remove: Vec<ChangeSetOperation>,
) -> UpdateChangeSetInput {
    UpdateChangeSetInput {
        agent_context_id: agent_context_id.to_string(),
        change_set_id: change_set_id.to_string(),
        change_set_version,
        operations_to_remove,
        client_token: None,
    }
}

/// `UpdateChangeSet` over `input`, which must be served.
async fn edited(wire: &Wire, case: &str, input: &UpdateChangeSetInput) -> UpdateChangeSetOutput {
    edited_answered(wire, case, input).await.1
}

/// The same edit, with the BYTES it answered with beside the decoded output.
async fn edited_answered(
    wire: &Wire,
    case: &str,
    input: &UpdateChangeSetInput,
) -> (bytes::Bytes, UpdateChangeSetOutput) {
    wire.answered(
        case,
        "UpdateChangeSet",
        UPDATE_CHANGE_SET_INPUT_SCHEMA,
        input,
        SUCCESS,
    )
    .await
}

/// `UpdateChangeSet` over `input`, which must be refused: its status, and every text
/// member of the envelope.
async fn refused(
    wire: &Wire,
    case: &str,
    input: &UpdateChangeSetInput,
) -> (u16, BTreeMap<String, String>) {
    wire.refused_members(
        case,
        "UpdateChangeSet",
        UPDATE_CHANGE_SET_INPUT_SCHEMA,
        input,
    )
    .await
}

/// The error code an rpcv2Cbor envelope names.
fn code_of(members: &BTreeMap<String, String>) -> String {
    members
        .get("__type")
        .map(|value| value.rsplit('#').next().unwrap_or_default().to_string())
        .unwrap_or_default()
}

/// The message an rpcv2Cbor envelope carries.
fn message_of(members: &BTreeMap<String, String>) -> String {
    members.get("message").cloned().unwrap_or_default()
}

/// Hold the stored change set `id` at `status`, through the SAME accessor the handlers
/// read: a change set a curator decided, or one whose apply failed, stands in a status no
/// sequence of this API's calls reaches.
fn hold_the_change_set_at(wire: &Wire, case: &str, id: &str, status: &str) {
    let state = wire.store();
    let mut store = state.lock();
    let record = store
        .change_sets
        .get_mut(id)
        .unwrap_or_else(|| panic!("case {case:?}: the created change set is in the store"));
    record.status = status.to_string();
}

/// An edit drops exactly the items it names and keeps every other one, whatever kind
/// they are, however many it drops, and in whichever form it addresses the agent
/// context — and the change set it answers is the one both reads report.
#[tokio::test]
async fn a_held_change_set_drops_exactly_the_operations_the_edit_names() {
    let wire = Wire::new();
    let case = "an agent context that enforces a curation policy";
    let policy = enforced_curation_policy(&wire, case, "edit-policy").await;
    let agent_context_id =
        agent_context(&wire, case, "edit-context", Some(vec![policy.clone()])).await;

    // Each row names the positions in the written list the edit drops, which is how the
    // caller reads them back from `ListChangeSetOperations`.
    let rows: Vec<(&str, Vec<ChangeSetOperation>, Vec<usize>, bool)> = vec![
        ("one of several node puts", node_puts(3), vec![1], false),
        ("the only item", node_puts(1), vec![0], false),
        ("an edge put", every_kind_of_item(), vec![1], false),
        ("an update of a node", every_kind_of_item(), vec![2], false),
        ("an update of an edge", every_kind_of_item(), vec![3], false),
        ("a delete of a node", every_kind_of_item(), vec![4], false),
        ("a delete of an edge", every_kind_of_item(), vec![5], false),
        (
            "several items at once",
            every_kind_of_item(),
            vec![0, 3, 4],
            false,
        ),
        (
            "every item the change set holds",
            every_kind_of_item(),
            vec![0, 1, 2, 3, 4, 5],
            false,
        ),
        ("no item at all", every_kind_of_item(), Vec::new(), false),
        (
            "the ARN form of the agent context",
            every_kind_of_item(),
            vec![2, 5],
            true,
        ),
    ];

    for (case, written, dropped, by_arn) in rows {
        let created = held_change_set(
            &wire,
            case,
            &agent_context_id,
            written.clone(),
            None,
        )
        .await;
        let (before_body, before) =
            read_answered(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            before.change_set_version, FIRST_VERSION,
            "case {case:?}: a created change set stands at version {FIRST_VERSION}, got {}",
            before.change_set_version
        );

        // "Operations to remove, copied unchanged from ListChangeSetOperations."
        let reported = listed(&wire, case, &agent_context_id, &created.id).await;
        let operations_to_remove: Vec<ChangeSetOperation> = dropped
            .iter()
            .map(|index| reported[*index].clone())
            .collect();
        let kept: Vec<ChangeSetOperation> = written
            .iter()
            .enumerate()
            .filter(|(index, _)| !dropped.contains(index))
            .map(|(_, operation)| operation.clone())
            .collect();
        // "Versions are immutable, so a version number names one exact state of the
        // change set": an edit that drops nothing leaves the change set where it stood.
        let expected_version = if dropped.is_empty() {
            FIRST_VERSION
        } else {
            FIRST_VERSION + 1
        };

        let identifier = if by_arn {
            expected_agent_context_arn(&agent_context_id)
        } else {
            agent_context_id.clone()
        };
        let (answer_body, answer) = edited_answered(
            &wire,
            case,
            &edit(
                &identifier,
                &created.id,
                before.change_set_version,
                operations_to_remove,
            ),
        )
        .await;

        assert_eq!(
            (
                answer.id.as_str(),
                answer.agent_context_id.as_str(),
                answer.status.as_str(),
                answer.change_set_version,
            ),
            (
                created.id.as_str(),
                agent_context_id.as_str(),
                PENDING,
                expected_version,
            ),
            "case {case:?}: expected the held change set at version {expected_version}, got \
             {answer:?}"
        );
        assert_eq!(
            (
                answer.access_control.as_deref(),
                answer.generated_by.as_deref(),
            ),
            (Some(NO_ACL), Some(DIRECT_MODIFICATION)),
            "case {case:?}: expected the change set's own access control and activity, got \
             {answer:?}"
        );
        assert_eq!(
            wire_instant(case, &answer_body, "createdAt"),
            wire_instant(case, &before_body, "createdAt"),
            "case {case:?}: an edit does not move createdAt, got {:?} after {:?}",
            wire_instant(case, &answer_body, "createdAt"),
            wire_instant(case, &before_body, "createdAt")
        );
        // `updatedAt` is "when the change set was last updated, such as when … its
        // operations were edited", so an edit that changed the content moves it and one
        // that changed nothing does not. The two instants can be ONE published instant
        // apart, which only the bytes the answer carried tell apart ([`instant`]).
        let stamped = wire_instant(case, &answer_body, "updatedAt");
        let stood_at = wire_instant(case, &before_body, "updatedAt");
        if dropped.is_empty() {
            assert_eq!(
                stamped, stood_at,
                "case {case:?}: an edit that drops nothing leaves updatedAt where it stood, \
                 got {stamped:?} after {stood_at:?}"
            );
        } else {
            assert!(
                stamped > stood_at,
                "case {case:?}: an edit moves updatedAt past the instant the change set \
                 carried, got {stamped:?} after {stood_at:?}"
            );
        }

        // The content the edit left behind, through the only read that returns it.
        let held = held_items(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            held,
            expected(&kept),
            "case {case:?}: expected the change set to hold every item the edit did not \
             name, got {held:?}"
        );

        // The metadata read reports the same record the edit answered.
        let (after_body, after) = read_answered(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            (
                after.change_set_version,
                wire_instant(case, &after_body, "updatedAt")
            ),
            (answer.change_set_version, stamped),
            "case {case:?}: the read must report the version and instant the edit left, got \
             {after:?}"
        );
    }
}

/// A change set that is not held for curator review refuses the edit and keeps every
/// item — over every status `ChangeSetStatus` admits beside PENDING.
#[tokio::test]
async fn a_change_set_that_is_not_held_for_review_refuses_the_edit() {
    let wire = Wire::new();
    let case = "an agent context that enforces a curation policy";
    let policy = enforced_curation_policy(&wire, case, "settled-policy").await;
    let held_context = agent_context(&wire, case, "settled-context", Some(vec![policy])).await;
    // A change set no curation policy holds is applied by the time the create answers,
    // which is the one status a sequence of calls reaches without the store.
    let applied_context = agent_context(&wire, case, "applied-context", None).await;

    let written = every_kind_of_item();
    let applied = write(
        &wire,
        "a change set no curation policy held",
        &applied_context,
        written.clone(),
        None,
    )
    .await;
    assert_eq!(
        applied.status, PUBLISHED,
        "case \"a change set no curation policy held\": a change no policy holds is applied, \
         got {:?}",
        applied.status
    );

    let mut rows: Vec<(String, String, String, &str)> = vec![(
        "a change set no curation policy held".to_string(),
        applied_context.clone(),
        applied.id.clone(),
        PUBLISHED,
    )];
    for status in STATUSES_THAT_HOLD_NO_EDIT {
        let case = format!("a change set standing in {status}");
        let created = held_change_set(&wire, &case, &held_context, written.clone(), None).await;
        hold_the_change_set_at(&wire, &case, &created.id, status);
        rows.push((case, held_context.clone(), created.id, status));
    }

    for (case, agent_context_id, change_set_id, status) in rows {
        let case = case.as_str();
        let (http_status, members) = refused(
            &wire,
            case,
            &edit(&agent_context_id, &change_set_id, FIRST_VERSION, vec![
                every_kind_of_item()[0].clone(),
            ]),
        )
        .await;
        let code = code_of(&members);
        let message = message_of(&members);
        let sentence = no_longer_editable(&change_set_id, status);
        assert_eq!(
            (http_status, code.as_str(), message.as_str()),
            (409, "ConflictException", sentence.as_str()),
            "case {case:?}: expected the modelled 409 stating {sentence:?}, got ({http_status}, \
             {code:?}, {message:?})"
        );

        // A refused edit writes nothing: the change set still holds everything.
        let held = held_items(&wire, case, &agent_context_id, &change_set_id).await;
        assert_eq!(
            held,
            expected(&written),
            "case {case:?}: a refused edit drops nothing, got {held:?}"
        );
        let after = read(&wire, case, &agent_context_id, &change_set_id).await;
        assert_eq!(
            after.change_set_version, FIRST_VERSION,
            "case {case:?}: a refused edit mints no version, got {}",
            after.change_set_version
        );
    }
}

/// An edit applies only to the change set the caller read: a version the change set no
/// longer stands at, and an item it no longer holds, are both refused, and both leave it
/// exactly as it stood.
#[tokio::test]
async fn an_edit_whose_view_of_the_change_set_is_stale_is_refused() {
    let wire = Wire::new();
    let case = "an agent context that enforces a curation policy";
    let policy = enforced_curation_policy(&wire, case, "version-policy").await;
    let agent_context_id = agent_context(&wire, case, "version-context", Some(vec![policy])).await;

    let written = every_kind_of_item();
    let created = held_change_set(&wire, case, &agent_context_id, written.clone(), None).await;
    // One edit, so the change set stands at a version past the one a first read reported
    // and no longer holds the item that edit dropped.
    let reported = listed(&wire, case, &agent_context_id, &created.id).await;
    let dropped = reported[0].clone();
    let answer = edited(
        &wire,
        "a first edit",
        &edit(
            &agent_context_id,
            &created.id,
            FIRST_VERSION,
            vec![dropped.clone()],
        ),
    )
    .await;
    let latest = answer.change_set_version;
    assert_eq!(
        latest,
        FIRST_VERSION + 1,
        "case \"a first edit\": the edit mints the next version, got {latest}"
    );
    let held_after_the_first_edit: Vec<ChangeSetOperation> = written[1..].to_vec();
    let still_held = listed(&wire, case, &agent_context_id, &created.id).await;

    // The rows differ along WHICH part of the caller's view is stale: the version it
    // presents (before the edit, past the latest, far past it) and the item it names (one
    // the edit already dropped, one this change set never held), each beside a part that
    // is current.
    let rows: Vec<(&str, i32, Vec<ChangeSetOperation>)> = vec![
        (
            "the version read before the edit",
            FIRST_VERSION,
            vec![still_held[0].clone()],
        ),
        (
            "the version after the latest",
            latest + 1,
            vec![still_held[0].clone()],
        ),
        (
            "a version far past the latest",
            latest + 1_000,
            vec![still_held[0].clone()],
        ),
        (
            "an item the first edit already dropped",
            latest,
            vec![dropped.clone()],
        ),
        (
            "an item this change set never held",
            latest,
            vec![put_node("concept", "never-written")],
        ),
        (
            "a held item beside one that was dropped",
            latest,
            vec![still_held[0].clone(), dropped],
        ),
    ];

    for (case, presented, operations_to_remove) in rows {
        let (http_status, members) = refused(
            &wire,
            case,
            &edit(
                &agent_context_id,
                &created.id,
                presented,
                operations_to_remove,
            ),
        )
        .await;
        let code = code_of(&members);
        let message = message_of(&members);
        let sentence = changed_since_read(&created.id);
        assert_eq!(
            (http_status, code.as_str(), message.as_str()),
            (409, "ConflictException", sentence.as_str()),
            "case {case:?}: expected the modelled 409 stating {sentence:?}, got ({http_status}, \
             {code:?}, {message:?})"
        );

        let held = held_items(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            held,
            expected(&held_after_the_first_edit),
            "case {case:?}: a refused edit drops nothing, got {held:?}"
        );
        let after = read(&wire, case, &agent_context_id, &created.id).await;
        assert_eq!(
            after.change_set_version, latest,
            "case {case:?}: a refused edit mints no version, got {}",
            after.change_set_version
        );
    }
}

/// An edit addressed to a change set this account does not hold under the agent context
/// it names is refused about the change set it asked for.
#[tokio::test]
async fn an_edit_of_a_change_set_this_account_does_not_hold_is_refused() {
    let wire = Wire::new();
    let case = "an agent context that enforces a curation policy";
    let policy = enforced_curation_policy(&wire, case, "missing-policy").await;
    let first = agent_context(&wire, case, "first-context", Some(vec![policy.clone()])).await;
    let second = agent_context(&wire, case, "second-context", Some(vec![policy])).await;
    let created = held_change_set(&wire, case, &first, node_puts(2), None).await;

    for (case, identifier, change_set_id) in [
        (
            "a change set id this account holds none of",
            first.clone(),
            ABSENT_CHANGE_SET.to_string(),
        ),
        (
            "a change set of another agent context",
            second,
            created.id.clone(),
        ),
        (
            "an agent context this account does not hold",
            ABSENT_AGENT_CONTEXT.to_string(),
            created.id.clone(),
        ),
        (
            "the ARN form of an agent context this account does not hold",
            expected_agent_context_arn(ABSENT_AGENT_CONTEXT),
            created.id.clone(),
        ),
    ] {
        let (http_status, members) = refused(
            &wire,
            case,
            &edit(&identifier, &change_set_id, FIRST_VERSION, Vec::new()),
        )
        .await;
        let code = code_of(&members);
        let message = message_of(&members);
        let sentence = format!("ChangeSet not found: {change_set_id}");
        assert_eq!(
            (http_status, code.as_str(), message.as_str()),
            (404, "ResourceNotFoundException", sentence.as_str()),
            "case {case:?}: expected the modelled 404 stating {sentence:?}, got ({http_status}, \
             {code:?}, {message:?})"
        );
        assert_eq!(
            members.get("resourceId").map(String::as_str),
            Some(change_set_id.as_str()),
            "case {case:?}: expected resourceId to report the change set addressed, got {:?}",
            members.get("resourceId")
        );
    }

    // The change set the cases above could not reach is still intact under its own agent
    // context.
    let held = held_items(&wire, "the change set itself", &first, &created.id).await;
    assert_eq!(
        held,
        expected(&node_puts(2)),
        "case \"the change set itself\": a refused edit drops nothing, got {held:?}"
    );
}

/// A retry carrying the same `clientToken` answers the change set's latest version and
/// writes nothing; the same token carrying another request is refused by naming the
/// member.
#[tokio::test]
async fn a_retry_with_the_same_token_answers_the_latest_version_without_writing_again() {
    let wire = Wire::new();
    let case = "an agent context that enforces a curation policy";
    let policy = enforced_curation_policy(&wire, case, "token-policy").await;
    let agent_context_id = agent_context(&wire, case, "token-context", Some(vec![policy])).await;

    let written = every_kind_of_item();
    let created = held_change_set(&wire, case, &agent_context_id, written.clone(), None).await;
    let reported = listed(&wire, case, &agent_context_id, &created.id).await;
    let request = UpdateChangeSetInput {
        client_token: Some("edit-token-1".to_string()),
        ..edit(
            &agent_context_id,
            &created.id,
            FIRST_VERSION,
            vec![reported[0].clone(), reported[2].clone()],
        )
    };
    let kept: Vec<ChangeSetOperation> = written
        .iter()
        .enumerate()
        .filter(|(index, _)| ![0, 2].contains(index))
        .map(|(_, operation)| operation.clone())
        .collect();

    let first = edited(&wire, "the first edit", &request).await;
    let retry = edited(&wire, "the same token, the same request", &request).await;
    assert_eq!(
        (
            retry.id.as_str(),
            retry.change_set_version,
            instant(retry.updated_at),
        ),
        (
            first.id.as_str(),
            first.change_set_version,
            instant(first.updated_at),
        ),
        "case \"the same token, the same request\": a retry answers the change set's latest \
         version without writing again, got {retry:?} after {first:?}"
    );
    let held = held_items(
        &wire,
        "the same token, the same request",
        &agent_context_id,
        &created.id,
    )
    .await;
    assert_eq!(
        held,
        expected(&kept),
        "case \"the same token, the same request\": the retry drops nothing further, got {held:?}"
    );

    // The same token carrying a DIFFERENT request is one request changed under a single
    // token, which the service refuses by naming `clientToken`.
    let (http_status, members) = refused(
        &wire,
        "the same token, another request",
        &UpdateChangeSetInput {
            operations_to_remove: vec![reported[1].clone()],
            ..request.clone()
        },
    )
    .await;
    let code = code_of(&members);
    let message = message_of(&members);
    assert_eq!(
        (http_status, code.as_str()),
        (400, "ValidationException"),
        "case \"the same token, another request\": expected a 400 ValidationException, got \
         ({http_status}, {code:?}, {message:?})"
    );
    assert!(
        message.contains("clientToken"),
        "case \"the same token, another request\": the refusal must name clientToken, got \
         {message:?}"
    );

    // A request the token does not replay is held to the version rule like any other.
    let (http_status, members) = refused(
        &wire,
        "another token, the same stale version",
        &UpdateChangeSetInput {
            client_token: Some("edit-token-2".to_string()),
            ..request.clone()
        },
    )
    .await;
    let code = code_of(&members);
    assert_eq!(
        (http_status, code.as_str()),
        (409, "ConflictException"),
        "case \"another token, the same stale version\": expected the version conflict, got \
         ({http_status}, {code:?}, {:?})",
        message_of(&members)
    );
}

/// An `ACL_RESTRICTED` change set's content is reachable by no caller of this API, so the
/// edit that would drop one of its items is refused exactly as the read that would page
/// them is.
#[tokio::test]
async fn an_edit_of_a_change_set_whose_content_is_restricted_is_refused() {
    let wire = Wire::new();
    let case = "an agent context that enforces a curation policy";
    let policy = enforced_curation_policy(&wire, case, "restricted-policy").await;
    let agent_context_id =
        agent_context(&wire, case, "restricted-context", Some(vec![policy])).await;

    // Every form of `accessControlConfig` that leaves the content restricted: "an absent
    // or empty accessControlList lets nobody read them", a list that allows only a named
    // reader, and a list that denies a reader it also allows ("Deny wins").
    let rows: Vec<(&str, AccessControlConfig)> = vec![
        ("no accessControlList at all", access_control(None)),
        ("an empty accessControlList", access_control(Some(Vec::new()))),
        (
            "an allow for one named reader",
            access_control(Some(vec![("ALLOW", "curator@example.com")])),
        ),
        (
            "a deny beside an allow for every reader",
            access_control(Some(vec![("ALLOW", "*"), ("DENY", "curator@example.com")])),
        ),
    ];

    for (case, config) in rows {
        let written = node_puts(2);
        let created = held_change_set(
            &wire,
            case,
            &agent_context_id,
            written.clone(),
            Some(config),
        )
        .await;
        assert_eq!(
            created.access_control.as_deref(),
            Some(ACL_RESTRICTED),
            "case {case:?}: expected the content to be restricted, got {:?}",
            created.access_control
        );

        let (http_status, members) = refused(
            &wire,
            case,
            &edit(
                &agent_context_id,
                &created.id,
                FIRST_VERSION,
                vec![written[0].clone()],
            ),
        )
        .await;
        let code = code_of(&members);
        let message = message_of(&members);
        assert_eq!(
            (http_status, code.as_str(), message.as_str()),
            (403, "AccessDeniedException", CONTENT_RESTRICTED),
            "case {case:?}: expected the modelled 403 stating {CONTENT_RESTRICTED:?}, got \
             ({http_status}, {code:?}, {message:?})"
        );

        // Nothing was dropped: the content is unreadable over the wire, so the store is
        // read through the same accessor the handlers use.
        let (held, version) = {
            let state = wire.store();
            let store = state.lock();
            let record = store
                .change_sets
                .get(&created.id)
                .unwrap_or_else(|| panic!("case {case:?}: the change set is in the store"));
            (record.operations.len(), record.version)
        };
        assert_eq!(
            (held, version),
            (written.len(), FIRST_VERSION),
            "case {case:?}: a refused edit drops nothing and mints no version, got \
             ({held}, {version})"
        );
    }
}

/// An edge of the change set holds on to the node put it names: dropping that put alone is
/// refused, and dropping the edge with it is served.
///
/// `PutOperation`: a node put's ID "comes from the ID rules of the node type's ontology",
/// and "An edge names its endpoints by these built IDs" — so an edge left naming a node no
/// operation of the change set writes is a change AWS Context could not apply.
#[tokio::test]
async fn an_edge_holds_on_to_the_node_put_it_names() {
    let wire = Wire::new();
    let case = "an agent context that enforces a curation policy";
    let policy = enforced_curation_policy(&wire, case, "endpoint-policy").await;
    let agent_context_id =
        agent_context(&wire, case, "endpoint-context", Some(vec![policy])).await;

    // The written items: two concept nodes, and an edge that names both by the IDs their
    // puts build.
    let written = vec![
        concept_node("revenue"),
        concept_node("gross-revenue"),
        put_edge(
            &concept_node_id("gross-revenue"),
            &concept_node_id("revenue"),
            "RELATES_TO",
        ),
    ];

    // The rows differ along which item of the pair the edit names: the depended-on node
    // alone (refused), the OTHER endpoint's node alone (refused the same way), the edge
    // alone (served, since nothing depends on an edge), and the node together with the
    // edge that named it (served).
    let rows: Vec<(&str, Vec<usize>, Option<String>)> = vec![
        (
            "the node an edge names",
            vec![0],
            Some(concept_node_id("revenue")),
        ),
        (
            "the node at the edge's other end",
            vec![1],
            Some(concept_node_id("gross-revenue")),
        ),
        ("the edge alone", vec![2], None),
        ("the node and the edge that names it", vec![0, 2], None),
        ("every item the change set holds", vec![0, 1, 2], None),
    ];

    for (case, dropped, orphaned) in rows {
        let created = held_change_set(&wire, case, &agent_context_id, written.clone(), None).await;
        let reported = listed(&wire, case, &agent_context_id, &created.id).await;
        let operations_to_remove: Vec<ChangeSetOperation> = dropped
            .iter()
            .map(|index| reported[*index].clone())
            .collect();
        let request = edit(
            &agent_context_id,
            &created.id,
            FIRST_VERSION,
            operations_to_remove,
        );

        match orphaned {
            Some(node_id) => {
                let (http_status, members) = refused(&wire, case, &request).await;
                let code = code_of(&members);
                let message = message_of(&members);
                let sentence = edge_needs_endpoint(&created.id, &node_id);
                assert_eq!(
                    (http_status, code.as_str(), message.as_str()),
                    (409, "ConflictException", sentence.as_str()),
                    "case {case:?}: expected the modelled 409 stating {sentence:?}, got \
                     ({http_status}, {code:?}, {message:?})"
                );
                let held = held_items(&wire, case, &agent_context_id, &created.id).await;
                assert_eq!(
                    held,
                    expected(&written),
                    "case {case:?}: a refused edit drops nothing, got {held:?}"
                );
            }
            None => {
                let answer = edited(&wire, case, &request).await;
                let kept: Vec<ChangeSetOperation> = written
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| !dropped.contains(index))
                    .map(|(_, operation)| operation.clone())
                    .collect();
                assert_eq!(
                    answer.change_set_version,
                    FIRST_VERSION + 1,
                    "case {case:?}: the edit mints the next version, got {}",
                    answer.change_set_version
                );
                let held = held_items(&wire, case, &agent_context_id, &created.id).await;
                assert_eq!(
                    held,
                    expected(&kept),
                    "case {case:?}: expected the change set to hold every item the edit did \
                     not name, got {held:?}"
                );
            }
        }
    }
}
