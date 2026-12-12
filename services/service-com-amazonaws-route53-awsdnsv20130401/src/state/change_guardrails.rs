// SPDX-License-Identifier: CC0-1.0

//! The CHANGE GUARDRAILS a hosted zone has turned on, which of them the zone's TIER offers,
//! and how a change batch is held against the ones that are on.
//!
//! `ChangeGuardrail`'s own documentation: "A Change Guardrail and its status. A Change
//! Guardrail checks each change to the records in a hosted zone, and rejects the change if
//! the check fails. … When you submit a `ChangeResourceRecordSets` request, Route 53 checks
//! each change against every guardrail that is turned on. If a check fails, Route 53 rejects
//! the whole request and returns an error that identifies the guardrail. If every check
//! passes, Route 53 applies the changes." So a guardrail is not decoration: which ones are
//! ON is per-zone state, and the change path reads that state to decide.
//!
//! Which guardrails exist is the SERVICE's catalog ([`crate::state::CHANGE_GUARDRAILS`]);
//! which of them a zone MAY turn on is decided by the zone's tier
//! ([`ADVANCED_TIER_GUARDRAILS`]); which of them ARE on is per-zone state, and
//! `CreateHostedZone$ChangeGuardrails` and `UpdateHostedZoneFeatures$ChangeGuardrails` are
//! the two requests that set it.
//!
//! A request names SOME guardrails and a status for each, so it is applied to the set the
//! zone holds rather than replacing it: a guardrail the request does not name keeps the
//! status it had. The whole request is validated before anything is committed, so a request
//! naming one unusable entry leaves the zone exactly as it was.
//!
//! Of the guardrails a zone can turn on, [`change_problems`] evaluates `NS_OCCLUSION_CHECK`:
//! it is the one whose refusal this emulator has observed Route 53 word, and each of the
//! other five waits on the same evidence for its own — so a zone that has turned one of those
//! on still sees its changes applied. Every guardrail this module DOES evaluate is evaluated
//! for every zone that has turned it on.

use std::collections::{BTreeMap, BTreeSet};

use crate::ops::types::{ChangeGuardrail, ResourceRecordSet};
use crate::state::zone_tree::{self, RECORD_TYPE_NS};
use crate::state::{
    dns_sort_key, DnsNameKey, RecordKey, StoredZone, CHANGE_GUARDRAILS,
    CHANGE_GUARDRAIL_DISABLED, CHANGE_GUARDRAIL_ENABLED, HOSTED_ZONE_TIER_ADVANCED,
};

/// The Change Guardrails only the `ADVANCED` tier offers.
///
/// `ChangeGuardrail$Name`'s own documentation closes with "The tier of the hosted zone
/// determines which guardrails it includes and which ones you can turn on", so the catalog
/// splits by tier. The split is the one the per-guardrail documentation draws: the three
/// `NS_…` checks judge the NS record a change CARRIES ("rejects an NS record whose value
/// looks like a Route 53 name server but isn't one", "rejects an NS record that delegates a
/// subdomain to Route 53 name servers that don't host it", "rejects a change that leaves
/// records under a delegated subdomain"), so every zone includes them, while these three
/// reject a DELETE because of what ELSE still relies on the record — an alias record
/// pointing at it, queries still arriving for it, resolvers still being referred to it —
/// which is the kind of per-zone usage knowledge the `ADVANCED` tier is the tier of
/// ("`ADVANCED` is a tier that includes Change History and offers more optional features").
pub const ADVANCED_TIER_GUARDRAILS: &[&str] = &[
    "ALIAS_TARGET_CHECK",
    "ACTIVE_RECORD_CHECK",
    "ACTIVE_DELEGATION_CHECK",
];

/// The guardrail that refuses a change leaving records under a delegated subdomain.
///
/// `ChangeGuardrail$Name`'s own documentation for it: "This guardrail rejects a change that
/// leaves records under a delegated subdomain, where resolvers never use them."
pub const NS_OCCLUSION_CHECK: &str = "NS_OCCLUSION_CHECK";

/// Whether the tier `tier` offers the guardrail `name`.
pub fn available_in_tier(name: &str, tier: &str) -> bool {
    tier == HOSTED_ZONE_TIER_ADVANCED || !ADVANCED_TIER_GUARDRAILS.contains(&name)
}

/// How the service words the refusal of a request asking for a feature the zone's tier does
/// not offer: the feature's name and the tier the zone is in are the variable parts.
pub fn feature_not_available_message(feature: &str, tier: &str) -> String {
    format!("Feature {feature} is not available for tier {tier}")
}

/// Drop from `enabled` every guardrail the tier `tier` does not offer.
///
/// `UpdateHostedZoneTier`'s own documentation: "When the hosted zone moves to a new tier …
/// Route 53 also disables any enabled features that the new tier doesn't include." A
/// guardrail outside the new tier is such a feature, so a zone that moves down to a tier
/// without it comes out with it off rather than holding a guardrail its tier does not offer.
pub fn retain_available_in_tier(enabled: &mut BTreeSet<String>, tier: &str) {
    enabled.retain(|name| available_in_tier(name, tier));
}

/// Apply the guardrail statuses `requested` asks for to the set of guardrails a zone has
/// turned on, or report why the request cannot be applied.
///
/// `tier` is the tier the zone is in ([`StoredZone::hosted_zone_tier`]) — `None` for a zone
/// that is in no tier at all, which has no tier to hold a request against: a private hosted
/// zone is "visible only in the VPCs that you specify" (`HostedZoneConfig$PrivateZone`), so it
/// is in no tier, reports neither a `HostedZoneTier` nor a guardrail set, and
/// `UpdateHostedZoneTier` refuses to move it between tiers — there is no tier of such a zone
/// for this gate to hold a request against or to name in its refusal.
///
/// `Err` carries the refusal text for the caller's `InvalidInput`: a name outside the
/// service's catalog names no guardrail, a guardrail outside the zone's tier is no feature
/// of that zone, a status outside the modelled pair is no status for one, and naming the
/// same guardrail twice asks for two statuses at once.
pub fn apply(
    enabled: &mut BTreeSet<String>,
    requested: &[ChangeGuardrail],
    tier: Option<&str>,
) -> Result<(), String> {
    let mut updated = enabled.clone();
    let mut named: Vec<&str> = Vec::with_capacity(requested.len());
    for guardrail in requested {
        if !CHANGE_GUARDRAILS.contains(&guardrail.name.as_str()) {
            return Err(format!(
                "Invalid request: {} is not a change guardrail",
                guardrail.name
            ));
        }
        // A guardrail the zone's tier does not offer is not a feature of that zone, so a
        // request naming it asks for something the zone cannot have — whichever status it
        // asks for.
        if let Some(tier) = tier.filter(|tier| !available_in_tier(&guardrail.name, tier)) {
            return Err(feature_not_available_message(&guardrail.name, tier));
        }
        if named.contains(&guardrail.name.as_str()) {
            return Err(format!(
                "Invalid request: the change guardrail {} is named more than once",
                guardrail.name
            ));
        }
        named.push(guardrail.name.as_str());
        match guardrail.status.as_str() {
            CHANGE_GUARDRAIL_ENABLED => {
                updated.insert(guardrail.name.clone());
            }
            CHANGE_GUARDRAIL_DISABLED => {
                updated.remove(&guardrail.name);
            }
            other => {
                return Err(format!(
                    "Invalid request: {other} is not a status of the change guardrail {}",
                    guardrail.name
                ));
            }
        }
    }
    *enabled = updated;
    Ok(())
}

/// The problems the guardrails `zone` has turned ON find in a change batch, one per RRSet
/// the batch writes that a guardrail refuses — empty when no armed guardrail refuses
/// anything, and empty for a zone with no guardrail on.
///
/// `staged` is the batch as an OVERLAY on the zone's record sets (`Some` to write, `None` to
/// remove), so every check is judged over the state the batch would LEAVE: a record set the
/// same batch removes is not there to be occluded, and a delegation the same batch removes
/// does not occlude.
pub fn change_problems(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if zone.enabled_change_guardrails.contains(NS_OCCLUSION_CHECK) {
        problems.extend(occlusion_problems(zone, staged));
    }
    problems
}

/// What `NS_OCCLUSION_CHECK` refuses: one message per RRSet the batch WRITES that would
/// stand on either side of an occlusion — the NS record set that delegates a name away from
/// this zone, and a record set under such a delegation.
///
/// An NS record set at a name other than the zone's apex hands that name and everything
/// below it to another zone's name servers ([`crate::state::zone_tree::delegation_cut`]), so
/// a record set below it is never reached: a resolver follows the delegation instead. That is
/// the change this guardrail rejects — "a change that leaves records under a delegated
/// subdomain, where resolvers never use them" — and it is judged from the changes the batch
/// WRITES, because a batch that removes one of the two sides leaves no occlusion behind.
fn occlusion_problems(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
) -> Vec<String> {
    let apex = dns_sort_key(&zone.name);
    let mut problems = Vec::new();
    for (key, record) in staged
        .iter()
        .filter_map(|(key, pending)| pending.as_ref().map(|record| (key, record)))
    {
        // The written record set IS a delegation: everything the batch would leave below it
        // becomes unreachable. The zone's own apex NS record set is not a delegation — it is
        // the zone's own authority — so it occludes nothing.
        if record.r#type == RECORD_TYPE_NS && key.name_sort_key != apex {
            if let Some(occluded) = first_surviving_below(&zone.records, staged, &key.name_sort_key)
            {
                problems.push(occluding_delegation_message(record, occluded));
                continue;
            }
        }
        // The written record set stands UNDER a delegation the batch would leave: the
        // closest one above it is the delegation that would occlude it.
        if let Some(delegation) = delegation_above(zone, staged, &record.name) {
            problems.push(occluded_record_message(record, &delegation));
        }
    }
    problems
}

/// How a guardrail words one refused RRSet: the RRSet it is about, the guardrail that refused
/// it, and why.
fn guardrail_message(record: &ResourceRecordSet, guardrail: &str, explanation: &str) -> String {
    format!(
        "RRSet with DNS name {}, type {}. {guardrail}: {explanation}",
        record.name, record.r#type
    )
}

/// The refusal of the NS record set that would occlude `occluded`.
fn occluding_delegation_message(
    delegation: &ResourceRecordSet,
    occluded: &ResourceRecordSet,
) -> String {
    guardrail_message(
        delegation,
        NS_OCCLUSION_CHECK,
        &format!(
            "The {RECORD_TYPE_NS} record at '{}' cannot be created because it would occlude \
             existing record '{}' ({}). This record would become unreachable as queries would \
             be delegated to the new nameservers. Verify intended records to keep exist in the \
             delegation target zone and delete the records in this change batch or opt out once \
             you are sure it is safe.",
            delegation.name, occluded.name, occluded.r#type
        ),
    )
}

/// The refusal of a record set that would stand under the delegation at `delegation`.
fn occluded_record_message(record: &ResourceRecordSet, delegation: &str) -> String {
    guardrail_message(
        record,
        NS_OCCLUSION_CHECK,
        &format!(
            "The {} record '{}' cannot be created because it would be occluded by the \
             {RECORD_TYPE_NS} delegation at '{delegation}'. Records below an \
             {RECORD_TYPE_NS} delegation are served by the delegated nameservers, not this \
             hosted zone. Create the records in the child zone or remove the parent \
             {RECORD_TYPE_NS} in the same batch if safe.",
            record.r#type, record.name
        ),
    )
}

/// The DELEGATION `name` would stand under in the state the batch would leave: the name of
/// the closest `NS` record set above it, other than the zone's own apex.
///
/// Walked through the ONE reading of the delegation tree every caller takes
/// ([`zone_tree::nearest_delegation`]), with this caller's two differences: the record sets
/// are read through the batch's overlay, and a delegation AT the name is not one above it.
fn delegation_above(
    zone: &StoredZone,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    name: &str,
) -> Option<String> {
    zone_tree::nearest_delegation(&zone.name, name, false, |ancestor| {
        surviving_group_exists(
            &zone.records,
            staged,
            &dns_sort_key(ancestor),
            RECORD_TYPE_NS,
        )
    })
}

/// Whether the state the batch would leave holds a record set of `rr_type` at `name`: a
/// stored one the overlay does not touch, or one the overlay writes.
fn surviving_group_exists(
    stored: &BTreeMap<RecordKey, ResourceRecordSet>,
    staged: &BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    name: &DnsNameKey,
    rr_type: &str,
) -> bool {
    let from = RecordKey {
        name_sort_key: name.clone(),
        rr_type: rr_type.to_string(),
        set_identifier: None,
    };
    let is_group = |key: &RecordKey| key.name_sort_key == *name && key.rr_type == rr_type;
    stored
        .range(from.clone()..)
        .take_while(|(key, _)| is_group(key))
        .any(|(key, _)| !staged.contains_key(key))
        || staged
            .range(from..)
            .take_while(|(key, _)| is_group(key))
            .any(|(_, pending)| pending.is_some())
}

/// The record set the state the batch would leave holds at the first name strictly BELOW
/// `delegation`, in the order `ListResourceRecordSets` reports names in.
///
/// Both walks are a CONTIGUOUS `BTreeMap` range: a name's whole subtree shares its sort
/// position's prefix ([`DnsNameKey`] opens with the reversed labels), so the work is bounded
/// by that subtree rather than by the zone.
fn first_surviving_below<'a>(
    stored: &'a BTreeMap<RecordKey, ResourceRecordSet>,
    staged: &'a BTreeMap<RecordKey, Option<ResourceRecordSet>>,
    delegation: &DnsNameKey,
) -> Option<&'a ResourceRecordSet> {
    // The subtree opens at the delegation's own sort position, since every name below it
    // sorts after that: the delegation's own record sets are in the range and are dropped by
    // the exact `is_below` test.
    let from = RecordKey {
        name_sort_key: delegation.clone(),
        // Every modelled `RRType` sorts after the empty string, so the range opens before
        // the first type at this name.
        rr_type: String::new(),
        set_identifier: None,
    };
    let in_subtree = |key: &RecordKey| key.name_sort_key.shares_subtree_prefix(delegation);
    let stored_first = stored
        .range(from.clone()..)
        .take_while(|(key, _)| in_subtree(key))
        .filter(|(key, _)| !staged.contains_key(*key))
        .find(|(key, _)| key.name_sort_key.is_below(delegation));
    let staged_first = staged
        .range(from..)
        .take_while(|(key, _)| in_subtree(key))
        .filter_map(|(key, pending)| pending.as_ref().map(|record| (key, record)))
        .find(|(key, _)| key.name_sort_key.is_below(delegation));
    match (stored_first, staged_first) {
        (Some(stored_hit), Some(staged_hit)) => Some(if stored_hit.0 <= staged_hit.0 {
            stored_hit.1
        } else {
            staged_hit.1
        }),
        (Some(stored_hit), None) => Some(stored_hit.1),
        (None, staged_hit) => staged_hit.map(|(_, record)| record),
    }
}
