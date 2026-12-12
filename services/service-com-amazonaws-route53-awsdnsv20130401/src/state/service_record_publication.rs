// SPDX-License-Identifier: CC0-1.0

//! The record sets ANOTHER emulated service publishes into a hosted zone of the account,
//! on the account's behalf.
//!
//! Several services write DNS records for a resource of theirs into whichever public
//! hosted zone of the account answers for the name, so the client has nothing to publish
//! by hand. The zone, the record sets inside it and the name servers that answer out of
//! them are THIS service's, so such a publication happens HERE, against the one store this
//! service's own operations read and its name servers answer from
//! ([`super::authoritative_dns`]) — the way a service that created a zone records itself on
//! that zone ([`super::managed_zone`]). There is therefore one copy of the record:
//! `ListResourceRecordSets` reports it, and a query carried to the zone's own name servers
//! is answered out of it, because both read the record set this wrote.
//!
//! What a record carries is the PUBLISHING service's: it names the resource that service
//! created and the target that service serves it at, so nothing here invents a name, a type
//! or a value. What this module decides is only what belongs to the DNS: WHICH zone of the
//! account answers for the name ([`authoritative_public_zone`], the rule this service's own
//! name servers answer by), and that a zone cannot be grown past the record sets one zone
//! may hold ([`MAX_RECORD_SETS_PER_ZONE`]).
//!
//! A name no public zone of the account covers is published NOWHERE and reported as such,
//! which is the position every such name is in: the account publishes no authority for it,
//! so there is nothing for this service to write into.
//!
//! LOCK ORDER: only this store's lock is taken, and only for the one write, so the
//! publishing service holds no lock of its own while it runs.

use crate::ops::types::{ResourceRecord, ResourceRecordSet};
use crate::state::{
    canonical_dns_name, name_is_in_zone, ComAmazonawsRoute53Awsdnsv20130401State, RecordKey,
    StoredZone, MAX_RECORD_SETS_PER_ZONE,
};

/// Publish `value` at `name` as a record set of type `rr_type`, with `ttl`, into the public
/// hosted zone of the account that answers for `name`.
///
/// Answers the bare id of the zone the record was published in, and `None` when nothing was
/// published: an engine carrying no store of this service, a name no public zone of the
/// account covers, and a zone already holding as many record sets as one zone may hold.
///
/// The publication is an UPSERT of the record set standing alone at that name and type: a
/// service that publishes a record for its own resource twice (the same association created
/// again, a target that moved) leaves one record set behind rather than a second copy, and a
/// record set standing at the same name and type is replaced the way
/// `ChangeResourceRecordSets`' own `UPSERT` replaces it. The members of a routing GROUP there
/// — the record sets carrying a `SetIdentifier` — are a different record set each and are
/// left exactly as they stand.
pub fn publish_service_record<Eng: Send + Sync + 'static>(
    engine: &Eng,
    name: &str,
    rr_type: &str,
    value: &str,
    ttl: i64,
) -> Option<String> {
    let state = crate::state::service_state(engine)?;
    let mut store = state.lock();
    let zone_id = authoritative_public_zone(&store, name)?.id.clone();
    let record = ResourceRecordSet {
        // Stored in the one canonical form this service stores every record name in, so the
        // name a service publishes is the name its own operations and its name servers read
        // back, however the publisher spelled it.
        name: canonical_dns_name(name),
        r#type: rr_type.to_string(),
        ttl: Some(ttl),
        resource_records: Some(vec![ResourceRecord {
            value: value.to_string(),
        }]),
        ..ResourceRecordSet::default()
    };
    let key = RecordKey::of_record(&record);
    let zone = store.zones.get_mut(&zone_id)?;
    // The per-zone bound every other writer of a record set holds to: a zone the account has
    // filled takes no further record set, whoever publishes it.
    if !zone.records.contains_key(&key) && zone.records.len() >= MAX_RECORD_SETS_PER_ZONE {
        return None;
    }
    zone.records.insert(key, record);
    Some(zone_id)
}

/// Withdraw the record set a service published at `name` and `rr_type` carrying exactly
/// `value`, and answer whether one was taken away.
///
/// The VALUE has to match, so a record set the account has changed to something else of its
/// own is left where it is: a publishing service withdraws the record it published and never
/// a record somebody else stands behind.
pub fn withdraw_service_record<Eng: Send + Sync + 'static>(
    engine: &Eng,
    name: &str,
    rr_type: &str,
    value: &str,
) -> bool {
    let Some(state) = crate::state::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    let Some(zone_id) = authoritative_public_zone(&store, name).map(|zone| zone.id.clone()) else {
        return false;
    };
    let key = RecordKey::of(&canonical_dns_name(name), rr_type, None);
    let Some(zone) = store.zones.get_mut(&zone_id) else {
        return false;
    };
    let published = zone.records.get(&key).is_some_and(|record| {
        record
            .resource_records
            .iter()
            .flatten()
            .map(|data| data.value.as_str())
            .eq(::std::iter::once(value))
    });
    if !published {
        return false;
    }
    zone.records.remove(&key).is_some()
}

/// The PUBLIC hosted zone of the account that answers for `name`: the zone whose own name is
/// the longest suffix of it, which is the zone the name is delegated to.
///
/// `None` for a name under no public zone of the account. A PRIVATE zone is never one of
/// them: it is answered only inside the VPCs it is associated with, by the resolver of such
/// a VPC, and never by a public delegation — so a record published in one would not be
/// answered where the public DNS asks. Which names one zone covers is this service's own rule
/// ([`name_is_in_zone`]), so the trailing dot and the letter case a zone was created with do
/// not decide it.
///
/// This is the same reading the zone's own name servers answer a query by
/// ([`super::authoritative_dns`]), which is what makes a record published here the record
/// they answer with.
pub fn authoritative_public_zone<'store>(
    store: &'store ComAmazonawsRoute53Awsdnsv20130401State,
    name: &str,
) -> Option<&'store StoredZone> {
    store
        .zones
        .values()
        .filter(|zone| !zone.private_zone && name_is_in_zone(name, &zone.name))
        .max_by_key(|zone| zone.name.len())
}
