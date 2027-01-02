// SPDX-License-Identifier: CC0-1.0

//! The ITEMS a change set carries: the entity one `ChangeSetOperation` names, and
//! the rules every item of a write has to satisfy.
//!
//! `ChangeSetOperation` is "One operation of a change set … `CreateChangeSet` takes
//! it as the operation to write, `ListChangeSetOperations` returns it, and
//! `UpdateChangeSet` takes it to name an operation to remove", so the rules live
//! beside the record rather than in the file of the one operation that writes them:
//! the operations that write items and the operations that read them back are not
//! the same ones.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::*;
use crate::ops::types::{
    AnyValue, ChangeSetOperation, DeleteOperation, EdgeIdentifier, Entity, PutOperation,
    UpdateOperation,
};

/// The `properties` key that carries a node's type: "A node requires `nodeType`."
pub const NODE_TYPE_PROPERTY: &str = "nodeType";

/// The `properties` key a node's name can be written under, which `PutOperation`
/// names beside `nodeType` as a key AWS Context "refuses … on an edge".
pub const NODE_NAME_PROPERTY: &str = "nodeName";

/// The `properties` key that carries an edge's type: "An edge requires `edgeType`",
/// which "with the two node IDs names the edge".
pub const EDGE_TYPE_PROPERTY: &str = "edgeType";

/// The one `edgeType` a caller may not write: "`edgeType` can't be `MAPPED_TO`,
/// which is reserved for the ontology links that AWS Context writes.
/// `CreateChangeSet` refuses it with `ValidationException`."
pub const RESERVED_EDGE_TYPE: &str = "MAPPED_TO";

/// The input member a refusal about one item names, which is the list the item came
/// in: `CreateChangeSet`'s `operations`.
const OPERATIONS_MEMBER: &str = "operations";

/// What one entry of that list IS, which the refusal of an empty one names: the member's
/// own doc is "The operations to write, each a `ChangeSetOperation`", so one entry is one
/// operation.
const OPERATION_ITEM_NOUN: &str = "operation";

/// Why the operations a change set would carry cannot be written, or `None` when
/// they can.
///
/// `operations`' own doc: "The operations to write, each a `ChangeSetOperation`,
/// from 1 to 1,000. If the list is empty or names the same entity twice, the request
/// fails with `ValidationException`." The per-item rules are the ones the operation
/// shapes themselves state, so a request this admits is one every documented rule of
/// an item admits.
pub fn change_set_operations_rejection(
    operations: &[ChangeSetOperation],
) -> Option<ValidationException> {
    if operations.is_empty() {
        return Some(at_least_one(OPERATIONS_MEMBER, OPERATION_ITEM_NOUN));
    }
    let mut named = BTreeSet::new();
    for (index, operation) in operations.iter().enumerate() {
        if let Some(refusal) = operation_rejection(index, operation) {
            return Some(refusal);
        }
        if !named.insert(operation_entity(index, operation)) {
            let path = item_path(index);
            return Some(field_validation(
                &path,
                format!(
                    "{path} names an entity that an earlier operation of this change set \
                     already names. A change set can name each node or edge once."
                ),
            ));
        }
    }
    None
}

/// The entity one operation of a change set names, as a value two items of the same
/// write can be compared by — which is what "names the same entity twice" is about.
///
/// A node and an edge are told apart by the member of `Entity` the item sets
/// ("exactly one of `nodeId` or `edgeId`"), and an edge by its endpoints together
/// with its type, because "An edge delete requires `edgeType`, which with the two
/// node IDs names the edge" — two edges between the same pair of nodes are two
/// entities when their types differ.
///
/// A put of a NODE names no entity at all: "A node needs no `entity`, and … AWS
/// Context builds a node's ID from its `nodeType` and identity properties … and
/// ignores any `entity.nodeId` that you send", which `ListChangeSetOperations`
/// reports as "a placeholder of the form `~operations/<index>`, which isn't the
/// node's ID in the agent context". A placeholder is per ITEM, so no two node puts
/// of one write name one entity.
pub fn operation_entity(index: usize, operation: &ChangeSetOperation) -> String {
    match operation {
        ChangeSetOperation::Put(put) => match put.entity.as_ref() {
            Some(Entity::edgeId(edge)) => edge_entity(edge, Some(&put.properties)),
            _ => format!("put#{index}"),
        },
        ChangeSetOperation::Update(update) => {
            entity_of(&update.entity, Some(&update.properties))
        }
        ChangeSetOperation::Delete(delete) => {
            entity_of(&delete.entity, delete.properties.as_ref())
        }
    }
}

/// The entity an item's `Entity` names, read with the properties that complete it.
fn entity_of(entity: &Entity, properties: Option<&HashMap<String, AnyValue>>) -> String {
    match entity {
        Entity::nodeId(node_id) => format!("node:{node_id}"),
        Entity::edgeId(edge) => edge_entity(edge, properties),
    }
}

/// An edge, by the pair of nodes it runs between and the type that names it with
/// them.
fn edge_entity(edge: &EdgeIdentifier, properties: Option<&HashMap<String, AnyValue>>) -> String {
    let edge_type = properties
        .and_then(|properties| property_text(properties, EDGE_TYPE_PROPERTY))
        .unwrap_or_default();
    format!("edge:{edge_type}:{}->{}", edge.from, edge.to)
}

/// Why ONE item of the write cannot be written, or `None` when it can.
fn operation_rejection(
    index: usize,
    operation: &ChangeSetOperation,
) -> Option<ValidationException> {
    match operation {
        ChangeSetOperation::Put(put) => put_rejection(index, put),
        ChangeSetOperation::Update(update) => update_rejection(index, update),
        ChangeSetOperation::Delete(delete) => delete_rejection(index, delete),
    }
}

/// A `put` "writes a node or edge in full", so the type that identifies what it
/// writes is required: "A node requires `nodeType`. An edge requires `edgeType`."
fn put_rejection(index: usize, put: &PutOperation) -> Option<ValidationException> {
    let field = format!("{}.put.properties", item_path(index));
    match put.entity.as_ref() {
        // "Names the edge to write in `entity.edgeId`. Required for an edge."
        Some(Entity::edgeId(_)) => {
            edge_properties_rejection(&field, Some(&put.properties), true)
        }
        _ => node_properties_rejection(&field, &put.properties, true),
    }
}

/// An `update` "Changes the properties of a node or edge", merging into what is
/// stored — "only the properties that you include change" — so neither type is
/// required of it. The keys it does carry "mean what they mean on `PutOperation`".
fn update_rejection(index: usize, update: &UpdateOperation) -> Option<ValidationException> {
    let field = format!("{}.update.properties", item_path(index));
    match &update.entity {
        Entity::edgeId(_) => {
            edge_properties_rejection(&field, Some(&update.properties), false)
        }
        Entity::nodeId(_) => node_properties_rejection(&field, &update.properties, false),
    }
}

/// A `delete` "Removes a node or edge": "An edge delete requires `edgeType`, which
/// with the two node IDs names the edge. A node delete ignores `properties` on
/// input", so a node delete is held to nothing its properties carry.
fn delete_rejection(index: usize, delete: &DeleteOperation) -> Option<ValidationException> {
    let field = format!("{}.delete.properties", item_path(index));
    match &delete.entity {
        Entity::edgeId(_) => {
            edge_properties_rejection(&field, delete.properties.as_ref(), true)
        }
        Entity::nodeId(_) => None,
    }
}

/// Why the properties written on an EDGE cannot be written, or `None`.
///
/// `PutOperation`'s own list: "An edge names its endpoints in `entity.edgeId` and
/// its type in `properties.edgeType` … AWS Context refuses `nodeType` and `nodeName`
/// on an edge", and `edgeType` "can't be `MAPPED_TO`".
fn edge_properties_rejection(
    field: &str,
    properties: Option<&HashMap<String, AnyValue>>,
    type_required: bool,
) -> Option<ValidationException> {
    for key in [NODE_TYPE_PROPERTY, NODE_NAME_PROPERTY] {
        if properties.is_some_and(|properties| properties.contains_key(key)) {
            return Some(field_validation(
                field,
                format!("An edge cannot carry the properties entry {key}."),
            ));
        }
    }
    if properties.and_then(|properties| property_text(properties, EDGE_TYPE_PROPERTY))
        == Some(RESERVED_EDGE_TYPE)
    {
        return Some(field_validation(
            field,
            format!(
                "The edgeType {RESERVED_EDGE_TYPE} is reserved for the ontology links that \
                 AWS Context writes."
            ),
        ));
    }
    let typed = properties.is_some_and(|properties| properties.contains_key(EDGE_TYPE_PROPERTY));
    (type_required && !typed).then(|| {
        field_validation(
            field,
            format!("An edge requires the properties entry {EDGE_TYPE_PROPERTY}."),
        )
    })
}

/// Why the properties written on a NODE cannot be written, or `None`.
///
/// From the same list: "A node needs no `entity`, and AWS Context refuses
/// `edgeType` on a node", while a node "requires `nodeType`".
fn node_properties_rejection(
    field: &str,
    properties: &HashMap<String, AnyValue>,
    type_required: bool,
) -> Option<ValidationException> {
    if properties.contains_key(EDGE_TYPE_PROPERTY) {
        return Some(field_validation(
            field,
            format!("A node cannot carry the properties entry {EDGE_TYPE_PROPERTY}."),
        ));
    }
    (type_required && !properties.contains_key(NODE_TYPE_PROPERTY)).then(|| {
        field_validation(
            field,
            format!("A node requires the properties entry {NODE_TYPE_PROPERTY}."),
        )
    })
}

/// The text a property carries, or `None` when the property is absent or holds a
/// value of another of `AnyValue`'s types ("the member that is set determines the
/// value's type").
pub fn property_text<'a>(properties: &'a HashMap<String, AnyValue>, key: &str) -> Option<&'a str> {
    match properties.get(key) {
        Some(AnyValue::stringValue(text)) => Some(text.as_str()),
        _ => None,
    }
}

/// How a refusal addresses one item of the write, so a client reads back WHICH
/// operation of its list the service refused.
fn item_path(index: usize) -> String {
    format!("{OPERATIONS_MEMBER}[{index}]")
}

/// The `entity.nodeId` a node put is reported with: "a node's ID comes from its
/// properties, so AWS Context ignores `entity.nodeId`. `ListChangeSetOperations`
/// returns a node put's `entity.nodeId` as a placeholder of the form
/// `~operations/<index>`, which isn't the node's ID in the agent context."
///
/// The index is the item's position in the change set's own list, the position every
/// refusal about one item addresses it by ([`item_path`]), so the placeholder of an
/// item does not depend on which page reported it.
pub fn node_put_placeholder(index: usize) -> String {
    format!("{NODE_PUT_PLACEHOLDER_PREFIX}{index}")
}

/// What a node put's reported placeholder reads before the item's position.
const NODE_PUT_PLACEHOLDER_PREFIX: &str = "~operations/";

/// The item at `index` of a change set as a READ of it reports it: the item as it was
/// written, a node put under the placeholder this read answers in place of a node ID it
/// did not settle.
///
/// A read "Returns what one change set wrote", so an item is reported as it was
/// written — an edge names its own endpoints, and an update and a delete name the
/// entity they act on. A node put a CALLER sent is the one item whose entity the write
/// does not settle: "A node needs no `entity`", the service "ignores any `entity.nodeId`
/// that you send", and the ID it builds instead comes from "the ID rules of the node
/// type's ontology", which is not what this read answers — it "returns a node put's
/// `entity.nodeId` as a placeholder of the form `~operations/<index>`, which isn't the
/// node's ID in the agent context".
///
/// `ids_settled` is [`StoredChangeSet::node_ids_are_built`]: a change set AWS Context
/// wrote itself names each node by the ID IT built, which its own edges name as their
/// endpoints, so that ID is reported rather than a placeholder.
fn reported_operation(
    index: usize,
    operation: &ChangeSetOperation,
    ids_settled: bool,
) -> ChangeSetOperation {
    match operation {
        // An edge put names the edge it writes in `entity.edgeId`, so every other put
        // is a put of a node, whatever `entity.nodeId` it carried.
        ChangeSetOperation::Put(put)
            if !ids_settled && !matches!(put.entity, Some(Entity::edgeId(_))) =>
        {
            ChangeSetOperation::Put(PutOperation {
                entity: Some(Entity::nodeId(node_put_placeholder(index))),
                properties: put.properties.clone(),
            })
        }
        reported => reported.clone(),
    }
}

/// The sequence a change-set-operations page cursor names, so a cursor minted for one
/// collection cannot be replayed against another.
const OPERATIONS_PAGE_TOKEN_PREFIX: &str = "change-set-operations:";

impl ComAmazonawsContextContextState {
    /// One page of the items `change_set` holds: the items that resume where the page
    /// `next_token` was issued for stopped, at most `page_size` of them, in the change
    /// set's own order, and the token the NEXT page resumes after — `None` when
    /// nothing is left over. The whole answer is `None` when `next_token` names no
    /// position in this change set's content, which the caller refuses.
    ///
    /// The order is the operation's own — it "Returns what one change set wrote: every
    /// operation it holds … one page at a time, in order" — which is the order the
    /// write carried the items in, so a position in it is one index and the walk needs
    /// no sort.
    ///
    /// A token is bound to the CONTENT it was issued over, not only to the change set:
    /// `nextToken`'s doc refuses a token "issued before an `UpdateChangeSet` edit", and
    /// one "issued … for another change set", so a cursor whose sequence is not the one
    /// being paged names no position at all.
    pub fn change_set_operation_page(
        &self,
        change_set: &StoredChangeSet,
        next_token: Option<&str>,
        page_size: usize,
    ) -> Option<(Vec<ChangeSetOperation>, Option<String>)> {
        // The sequence a cursor of this walk belongs to, which is what tells a token of
        // THIS walk from one issued over another change set or over content an edit has
        // since changed.
        let sequence = operations_page_token_prefix(change_set);
        let resume_at = match next_token {
            None => 0,
            Some(token) => usize::try_from(
                decode_page_cursor(&self.page_token_key, &sequence, token)?.0,
            )
            .ok()?,
        };
        // Only the items this page reports are projected: the position is an index
        // into the stored order, so the walk reaches the page without rendering the
        // items before or after it.
        let ids_settled = change_set.node_ids_are_built();
        let page: Vec<ChangeSetOperation> = change_set
            .operations
            .iter()
            .enumerate()
            .skip(resume_at)
            .take(page_size)
            .map(|(index, operation)| reported_operation(index, operation, ids_settled))
            .collect();
        let reported_through = resume_at.saturating_add(page.len());
        Some((
            page,
            (reported_through < change_set.operations.len()).then(|| {
                encode_page_cursor(
                    &self.page_token_key,
                    &sequence,
                    operations_cursor(reported_through),
                )
            }),
        ))
    }
}

/// The sequence one change set's items are paged in, as the prefix every cursor of
/// that sequence carries: the collection, then the fixed-width digest of the change
/// set and the content the page was read over — so an edit that changes the content
/// ends the sequence the outstanding tokens name.
///
/// The digest keeps the SIZE of an issued token a property of this service rather
/// than of the change set it pages, however many items that change set holds.
fn operations_page_token_prefix(change_set: &StoredChangeSet) -> String {
    format!(
        "{OPERATIONS_PAGE_TOKEN_PREFIX}{}:",
        ::service_common::page_tokens::scope_digest(&format!(
            "{}\u{1f}{}",
            change_set.id,
            operations_fingerprint(&change_set.operations)
        ))
    )
}

/// A position in one change set's items as the cursor every listing of this service
/// is paged by: the items stand in the order the write carried them, which is a total
/// order already, so the index is the whole position and the tie-breaker the other
/// collections order by is unused.
fn operations_cursor(index: usize) -> PageCursor {
    (index as u128, 0)
}

/// ONE item of a change set as a value two items are COMPARED by: the member of
/// `ChangeSetOperation` it sets, the entity it names, and the properties it carries,
/// rendered in key order.
///
/// `ChangeSetOperation` carries no equality of its own, and an item's `properties` is a
/// MAP whose iteration order says nothing about the item that arrived in it — so two
/// items are told apart by this rendering rather than by their structure, and two items
/// carrying the same entries render alike however their maps happen to iterate.
///
/// The entity is rendered exactly as the item carries it, the node ID a put names
/// included: an item of an edit is "copied unchanged from ListChangeSetOperations", so
/// the value that read answered for a node put — "a placeholder of the form
/// `~operations/<index>`" — is part of what the caller is naming, and a put that names no
/// entity at all (the form a write carries) is not the same item as one that does.
pub fn operation_key(operation: &ChangeSetOperation) -> String {
    let (kind, entity, properties) = match operation {
        ChangeSetOperation::Put(put) => (
            "put",
            put.entity
                .as_ref()
                .map(|entity| entity_of(entity, Some(&put.properties)))
                .unwrap_or_else(|| UNNAMED_ENTITY.to_string()),
            Some(&put.properties),
        ),
        ChangeSetOperation::Update(update) => (
            "update",
            entity_of(&update.entity, Some(&update.properties)),
            Some(&update.properties),
        ),
        ChangeSetOperation::Delete(delete) => (
            "delete",
            entity_of(&delete.entity, delete.properties.as_ref()),
            delete.properties.as_ref(),
        ),
    };
    let ordered: BTreeSet<String> = properties
        .map(|properties| {
            properties
                .iter()
                .map(|(key, value)| format!("{key}={value:?}"))
                .collect()
        })
        .unwrap_or_default();
    format!("{kind}:{entity}:{ordered:?}")
}

/// What an item that names no entity renders as, which is the form a node put is WRITTEN
/// in: "A node needs no `entity`."
const UNNAMED_ENTITY: &str = "-";

impl StoredChangeSet {
    /// The node an edge the change set KEEPS would be left naming, if the items standing
    /// at the positions `named` were dropped — or `None` when every edge that stays keeps
    /// both of its endpoints.
    ///
    /// `PutOperation`: a node put's ID "comes from the ID rules of the node type's
    /// ontology" ([`built_node_id`]), and "An edge names its endpoints by these built
    /// IDs". So an edge of this change set whose endpoint is a node only this change set
    /// writes depends on the put that writes it: dropping that put on its own would leave
    /// the edge naming an endpoint nothing writes, which is not a change AWS Context can
    /// apply — so the edit is refused and the caller drops the edge in the same request.
    pub fn orphaned_endpoint(&self, named: &[usize]) -> Option<String> {
        let dropped: HashSet<usize> = named.iter().copied().collect();
        let ids_settled = self.node_ids_are_built();
        let mut losing: HashSet<String> = HashSet::new();
        let mut kept_nodes: HashSet<String> = HashSet::new();
        let mut kept_endpoints: Vec<String> = Vec::new();
        for (index, operation) in self.operations.iter().enumerate() {
            let ChangeSetOperation::Put(put) = operation else {
                continue;
            };
            if let Some(Entity::edgeId(edge)) = put.entity.as_ref() {
                if !dropped.contains(&index) {
                    kept_endpoints.push(edge.from.clone());
                    kept_endpoints.push(edge.to.clone());
                }
                continue;
            }
            // "Omit it to write a node": every other put writes a node, under the ID the
            // agent context knows it by.
            let node_id = match put.entity.as_ref() {
                Some(Entity::nodeId(node_id)) if ids_settled => node_id.clone(),
                _ => built_node_id(&put.properties),
            };
            if dropped.contains(&index) {
                losing.insert(node_id);
            } else {
                kept_nodes.insert(node_id);
            }
        }
        kept_endpoints
            .into_iter()
            .find(|endpoint| losing.contains(endpoint) && !kept_nodes.contains(endpoint))
    }

    /// The positions of the items `requested` names, or `None` when the change set no
    /// longer holds one of them.
    ///
    /// `operationsToRemove` carries "Operations to remove, copied unchanged from
    /// ListChangeSetOperations", so an item of the request is matched against the items
    /// of this change set AS THAT READ REPORTS THEM ([`reported_operation`]) rather than
    /// as they were written: a node put is named by the placeholder the read answered,
    /// which is its position in the change set's own list. An item named twice names two
    /// held copies, so a request names exactly what it asked for.
    ///
    /// An item the change set does not hold is not a no-op: the caller is naming what it
    /// read, and the change set no longer holding it — because an earlier edit dropped it,
    /// or renumbered the placeholders of the items that stayed — means the change set
    /// moved on after that read, which is the state the modelled 409 refuses.
    pub fn named_operations(&self, requested: &[ChangeSetOperation]) -> Option<Vec<usize>> {
        let ids_settled = self.node_ids_are_built();
        let mut held: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, operation) in self.operations.iter().enumerate() {
            held.entry(operation_key(&reported_operation(index, operation, ids_settled)))
                .or_default()
                .push(index);
        }
        let mut named = Vec::with_capacity(requested.len());
        for operation in requested {
            named.push(held.get_mut(&operation_key(operation))?.pop()?);
        }
        Some(named)
    }
}

/// The items of a write as ONE stable text, for the fingerprint a `clientToken`
/// retry is compared against.
///
/// Each item is rendered by [`operation_key`] — one rendering of an item, so the
/// fingerprint a retry is compared against and the key an edit finds an item by can
/// never disagree — under its position in the write, because a write carries its items
/// in order.
pub fn operations_fingerprint(operations: &[ChangeSetOperation]) -> String {
    let mut rendered = String::new();
    for (index, operation) in operations.iter().enumerate() {
        rendered.push_str(&format!("{index}:{};", operation_key(operation)));
    }
    rendered
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    /// A `put` of a node carrying one identifying property, which is the smallest item
    /// every documented rule of a node put admits.
    fn node_put(node_type: &str) -> ChangeSetOperation {
        ChangeSetOperation::Put(PutOperation {
            entity: None,
            properties: HashMap::from([(
                NODE_TYPE_PROPERTY.to_string(),
                AnyValue::stringValue(node_type.to_string()),
            )]),
        })
    }

    /// A stored change set carrying `operations`, written at a fixed instant: nothing
    /// here reads the clock.
    fn change_set(id: &str, operations: Vec<ChangeSetOperation>) -> StoredChangeSet {
        StoredChangeSet::proposed(
            id,
            "ac-00000000000000000000000000000000",
            operations,
            ACCESS_CONTROL_NO_ACL.to_string(),
            false,
            SystemTime::UNIX_EPOCH,
            1,
        )
    }

    /// The `nodeType` one reported item carries, which names which written item it is.
    fn node_type_of(operation: &ChangeSetOperation) -> Option<&str> {
        match operation {
            ChangeSetOperation::Put(put) => property_text(&put.properties, NODE_TYPE_PROPERTY),
            _ => None,
        }
    }

    /// The `entity.nodeId` one reported item carries.
    fn node_id_of(operation: &ChangeSetOperation) -> Option<&str> {
        match operation {
            ChangeSetOperation::Put(PutOperation {
                entity: Some(Entity::nodeId(node_id)),
                ..
            }) => Some(node_id.as_str()),
            _ => None,
        }
    }

    /// A token resumes the walk it was issued for, and names no position in any other
    /// sequence: not in another change set's items, and not in the items of the same
    /// change set once an edit has changed them.
    #[test]
    fn a_page_token_names_a_position_only_in_the_content_it_was_issued_over() {
        let store = ComAmazonawsContextContextState::default();
        let written = vec![node_put("A"), node_put("B"), node_put("C")];
        let record = change_set("cs-00000000000000000000000000000001", written.clone());

        let (first, token) = store
            .change_set_operation_page(&record, None, 1)
            .expect("case \"first page\": no token is read on a first page");
        assert_eq!(
            (first.len(), node_type_of(&first[0])),
            (1, Some("A")),
            "case \"first page\": expected the first written item alone, got {first:?}"
        );
        let token = token.expect("case \"first page\": two items are left over");

        let (second, _) = store
            .change_set_operation_page(&record, Some(&token), 1)
            .expect("case \"resumed page\": the token resumes its own walk");
        assert_eq!(
            (node_type_of(&second[0]), node_id_of(&second[0])),
            (Some("B"), Some("~operations/1")),
            "case \"resumed page\": expected the second written item under the placeholder \
             of its position in the change set, got {second:?}"
        );

        let other = change_set("cs-00000000000000000000000000000002", written);
        assert!(
            store
                .change_set_operation_page(&other, Some(&token), 1)
                .is_none(),
            "case \"another change set\": a token issued for one change set names no \
             position in another"
        );

        let edited = StoredChangeSet {
            operations: vec![node_put("A"), node_put("C")],
            ..record
        };
        assert!(
            store
                .change_set_operation_page(&edited, Some(&token), 1)
                .is_none(),
            "case \"edited change set\": a token issued before an edit names no position \
             in the edited content"
        );
    }
}
