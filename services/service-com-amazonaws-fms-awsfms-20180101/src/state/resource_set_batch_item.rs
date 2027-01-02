// SPDX-License-Identifier: CC0-1.0

//! What ONE item of a batch membership call is, read against the resource set
//! the call names.
//!
//! A resource set's membership is a SET of resource URIs, so whether the set
//! ALREADY holds an item is the first thing either membership operation has to
//! know, and it decides the item: a URI the set holds is associated, whatever
//! the set's `ResourceTypeList` says about it NOW, because it became a member
//! when it was associated and that list can be rewritten afterwards (by
//! `PutResourceSet`, which keeps the membership) and the organization's accounts
//! can change under it. Re-reading such a URI against the set's current
//! classification would have one half of this API report a resource the same
//! service holds associated as having "failed to associate"
//! (`BatchAssociateResourceResponse$FailedItems`) and the other half leave it
//! stuck in the set it was asked to remove it from.
//!
//! So the held reading lives here, once, beside the classifier it short-circuits
//! ([`super::resource_set_item_failure_reason`]) — like every other rule the two
//! batch membership operations share ([`super::MAX_RESOURCE_SET_ITEMS_PER_CALL`],
//! [`super::resource_set_batch_basis`], [`super::ResourceSetRecord::set_resources`])
//! — so the associating and the disassociating halves of one membership API
//! cannot read the same item differently.

use super::*;

/// What one item of a batch membership call is, against the set the call names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceSetBatchItem {
    /// The set already holds this URI: it IS associated. Associating it again is
    /// the same association and changes nothing; disassociating it removes it.
    /// Never a failure for either half — the set holds it, so nothing about it
    /// failed.
    Held,
    /// The set does not hold this URI, and nothing about the URI stops the set
    /// from holding it: associating it adds it, disassociating it removes
    /// nothing.
    Associable,
    /// The set does not hold this URI and could not hold it: the modelled
    /// `FailedItemReason` it failed on
    /// ([`super::resource_set_item_failure_reason`]).
    Failed(&'static str),
}

/// Read `uri` against `basis`, the resource set a batch membership call names.
///
/// `partition` and `accounts` are derived ONCE by the caller, exactly as
/// [`super::resource_set_item_failure_reason`] takes them, so classifying a
/// batch does not rebuild them per item.
pub fn resource_set_batch_item(
    uri: &str,
    basis: &ResourceSetBatchBasis,
    partition: &str,
    accounts: &BTreeSet<String>,
) -> ResourceSetBatchItem {
    // Membership first: a URI the set holds is a member, so it is not
    // re-classified against a `ResourceTypeList`, a Region or an organization
    // roster that may have been rewritten since it was associated.
    if basis.held.contains(uri) {
        return ResourceSetBatchItem::Held;
    }
    match resource_set_item_failure_reason(
        uri,
        &basis.region,
        partition,
        accounts,
        &basis.resource_types,
    ) {
        Some(reason) => ResourceSetBatchItem::Failed(reason),
        None => ResourceSetBatchItem::Associable,
    }
}
