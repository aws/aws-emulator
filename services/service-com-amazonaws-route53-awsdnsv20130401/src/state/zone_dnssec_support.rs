// SPDX-License-Identifier: CC0-1.0

//! Whether a hosted zone can have DNSSEC AT ALL, and the sentence a DNSSEC operation
//! addressed at one that cannot is refused with.
//!
//! DNSSEC signs the answers a zone publishes so that a resolver can verify them against the
//! chain of trust that starts at the DNS root: a zone is signed, its parent publishes the
//! delegation signer record for it, and resolvers follow that chain down. A PRIVATE hosted
//! zone is "visible only in the VPCs that you specify" (`HostedZoneConfig$PrivateZone`) — it
//! stands in no public parent and is answered only by the resolvers of its VPCs — so there
//! is no chain for it to hang from and nothing for this service to sign it into. Every
//! operation of the DNSSEC surface is therefore unsupported for such a zone, which is what
//! the `InvalidArgument` those operations model is about here, and the refusal is worded
//! ONCE for the whole service so each of them refuses it in the same words.

use crate::ops::types::InvalidArgument;
use crate::state::StoredZone;

/// How the service words the refusal of a DNSSEC operation on a zone that can have no
/// DNSSEC. Fixed text: the refusal is about the KIND of zone, so there is nothing of the
/// request in it.
pub const PRIVATE_ZONE_REFUSAL: &str = "Operation is unsupported for private hosted zones.";

/// The refusal a DNSSEC operation answers for `zone`, when that zone can have no DNSSEC.
///
/// `None` for a public hosted zone, which leaves the operation to serve its own DNSSEC
/// state. Each caller lifts this into the `InvalidArgument` of its OWN modelled error enum,
/// because a modelled error belongs to the operation that declares it.
pub fn unsupported_zone(zone: &StoredZone) -> Option<InvalidArgument> {
    zone.private_zone.then(|| InvalidArgument {
        message: Some(PRIVATE_ZONE_REFUSAL.to_string()),
    })
}
