// SPDX-License-Identifier: CC0-1.0

//! What a SINGLE-ITEM read reports: `GetItem`, and the per-element reads of
//! `BatchGetItem` and `TransactGetItems`.
//!
//! Those three differ from `Query` and `Scan` in having no page, no index and no filter:
//! one key addresses one item, so all that is left of what the read REPORTS is the
//! projection the request carried. The projection itself is read by the one reader every
//! read of this service reads it with ([`super::requested_projection`]) and applied by
//! the one that applies it ([`super::project_paths`]); this file is only where the two
//! meet for a single item, so the three handlers state that once rather than three times.
//!
//! What such a read reports of the item and whether the key held one at all are two
//! different facts: whether there is an item at the key decides whether anything is
//! reported, and the projection decides only the CONTENTS of what is reported — the map
//! with nothing in it, when it names no location of the item it was applied to.
//!
//! The `ItemResponse` a TRANSACTIONAL read hands each read back through states what it reports in
//! ONE optional member, and both readers that answer in that envelope — `TransactGetItems` and the
//! PartiQL read transaction — state it the same way: the member is there for every slot that has an
//! attribute to report, and absent for a slot that has none — a key that held no item, or an item
//! whose projection named no location of it ([`item_response_item`]). The map itself is never
//! transformed on the way out.
//!
//! A file of its own beside the item store rather than inside it, for the reason the
//! other read modules are: this is about what one REQUEST reports, not about what the
//! store holds. It is re-exported up to `crate::state`, so every caller names it
//! `crate::state::…`.

use super::{project_paths, DocumentPath, Item};

/// The `Item` a single-item read reports: what `projection` names of the item the key
/// addressed, or the whole item when the request named no projection — "If no attribute
/// names are specified, then all attributes are returned"
/// (`Get$ProjectionExpression`).
///
/// Whether there is an item at the key is the ONLY thing that decides whether there is
/// anything to report: "If there is no matching item, GetItem does not return any data and
/// there will be no Item element in the response" (`GetItem`). What the projection names
/// decides only the CONTENTS of what is reported, so an item that was found but whose
/// projection names no location of it is reported as the map with nothing in it that it
/// projected to.
///
/// The same holds for a read that reports its items as a LIST — `Query`, `Scan` and the
/// per-table list of a batched read: an element that projected nothing is still an element.
///
/// What the `ItemResponse` of a TRANSACTIONAL read carries is this same map, under the slot rule
/// that envelope keeps ([`item_response_item`]).
pub fn reported_item(item: Option<Item>, projection: Option<&[DocumentPath]>) -> Option<Item> {
    match (item, projection) {
        (Some(item), Some(paths)) => Some(project_paths(&item, paths)),
        (item, _) => item,
    }
}

/// The `Item` member of the `ItemResponse` a TRANSACTIONAL read reports for one slot — the slot of
/// a `TransactGetItems` get and the slot of a PartiQL read transaction's statement alike — over the
/// map `projected` holds: the map itself wherever the slot resolved to an item the projection named
/// something of, and `None` wherever the slot has no attribute to report.
///
/// `ItemResponse` carries one optional `Item` and nothing else
/// (`smithy_query(query="shape", shape="ItemResponse")`), and the envelope's own doc states what a
/// slot with nothing to report looks like: "If a requested item could not be retrieved, the
/// corresponding ItemResponse object is Null, or if the requested item has no projected attributes,
/// the corresponding ItemResponse object is an empty Map" (`TransactGetItems$Responses`). What is
/// an empty map there is the ItemResponse OBJECT — the slot with no member at all — so a key that
/// held no item and an item whose projection named no location of it are both reported as that
/// empty object, and the `Item` member is carried only where there is an attribute to put in it.
///
/// `projected` is what a single-item read reports for the same key and projection: nothing at all
/// for a key that held no item, and the map it projected to for one that did
/// ([`reported_item`]). This envelope reports the member only for a NON-empty map, which is the one
/// place that slot rule is written down — both readers of it name this function rather than each
/// deciding the member for itself, which is how the two came to answer the same condition
/// differently before. A caller that inlines it away takes the rule out of the tree with it.
#[inline]
pub fn item_response_item(projected: Option<Item>) -> Option<Item> {
    projected.filter(|item| !item.is_empty())
}

