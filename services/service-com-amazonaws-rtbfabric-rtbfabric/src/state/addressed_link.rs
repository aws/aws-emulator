// SPDX-License-Identifier: CC0-1.0

//! The one resolution of a link through the gateway it is on, and the rules every
//! change to a link follows once it is resolved.
//!
//! A link is addressed through the gateway it is on, which is how every link this
//! store holds is addressed: a link between two gateways ([`Link`](super::Link))
//! and a link with one end outside the fabric, of either direction. The three are
//! separate records — only a link between two gateways has a peer, which is why —
//! so resolving one of them is a walk of the three maps, and the members a change
//! reads and writes are held under different names around them. [`Addressed`]
//! borrows those members out of whichever record holds them, so the walk and the
//! rules below are stated ONCE for every kind of link and for every operation that
//! changes one: a link that has stopped where nothing moves it from takes no
//! change, the precondition a caller presents has to be the link's current one,
//! and an accepted change dates the record, makes that precondition stale and
//! leaves a link carrying traffic in `PENDING_UPDATE` with the clock owing it
//! `ACTIVE` again.

use std::time::SystemTime;

use super::{
    link_status_is_up, link_status_refusal_message, link_status_terminal,
    ComAmazonawsRtbfabricRtbfabricState, Flows, ModuleFlow, LINK_STATUS_PENDING_UPDATE,
    PROVISIONING_DELAY,
};

/// One link's members a change reads and writes, borrowed out of whichever record
/// holds them.
pub(super) struct Addressed<'record> {
    /// The link the change was addressed to, as the record names it.
    pub link_id: &'record str,
    status: &'record mut String,
    settles_at: &'record mut Option<SystemTime>,
    updated_at: &'record mut SystemTime,
    /// The flows the link runs, which `PutLinkFlows` changes.
    pub flows: &'record mut Flows,
    /// The module flow the link runs, which `UpdateLinkModuleFlow` changes.
    pub module_flow: &'record mut ModuleFlow,
    revision: &'record mut u64,
}

impl Addressed<'_> {
    /// Refuse the change where the link has stopped where nothing moves it from:
    /// it has nothing left to configure, and no later state of the store gives it
    /// one, so the refusal is the invalid-request class rather than the one a
    /// caller retries ([`link_status_terminal`]). Carries the words the refusal
    /// states.
    pub fn refuse_if_terminal(&self, gateway_id: &str) -> Result<(), String> {
        if link_status_terminal(self.status) {
            return Err(link_status_refusal_message(
                self.link_id,
                gateway_id,
                self.status,
                "configured",
            ));
        }
        Ok(())
    }

    /// Is `presented` the concurrency precondition this link stands at now?
    ///
    /// What a conditional write checks before it writes anything, against the
    /// token every read of the link hands out ([`super::lock_token`]).
    pub fn lock_token_is_current(&self, presented: &str) -> bool {
        presented == super::lock_token(self.link_id, *self.revision)
    }

    /// Record that a change has been accepted on this link, and answer the status
    /// the link now stands in.
    ///
    /// The record is dated at the instant the change was accepted, the
    /// precondition a caller read before it goes stale, and a link that is
    /// carrying traffic takes the change under live traffic: it reports
    /// `PENDING_UPDATE` and the clock owes it its way back up with the change in
    /// service. A link that is not up yet keeps the status its own lifecycle owes
    /// it; what it has just taken comes into service with the link.
    pub fn accepted(&mut self, now: SystemTime) -> String {
        *self.updated_at = now;
        *self.revision = self.revision.saturating_add(1);
        if link_status_is_up(self.status) {
            *self.status = LINK_STATUS_PENDING_UPDATE.to_string();
            *self.settles_at = Some(now + PROVISIONING_DELAY);
        }
        self.status.clone()
    }
}

/// Which of the three records a gateway holds the addressed link in, decided by
/// READING the store so that exactly one of them is then borrowed for the change.
enum Holder {
    /// A link between two gateways ([`super::Link`]).
    BetweenGateways,
    /// A link whose traffic arrives from outside the fabric.
    InboundExternal,
    /// A link whose traffic leaves the fabric.
    OutboundExternal,
}

impl ComAmazonawsRtbfabricRtbfabricState {
    /// The link `link_id` addressed through the gateway `gateway_id`, whichever
    /// kind of link that is, borrowed for a change to it; `None` when that gateway
    /// holds no link of that id, which is the not-found a caller is answered with.
    pub(super) fn addressed_link(
        &mut self,
        gateway_id: &str,
        link_id: &str,
    ) -> Option<Addressed<'_>> {
        let holder = if self.find_link(gateway_id, link_id).is_some() {
            Holder::BetweenGateways
        } else if self.find_inbound_external_link(gateway_id, link_id).is_some() {
            Holder::InboundExternal
        } else if self.find_outbound_external_link(gateway_id, link_id).is_some() {
            Holder::OutboundExternal
        } else {
            return None;
        };
        match holder {
            Holder::BetweenGateways => {
                let link = self.find_link_mut(gateway_id, link_id)?;
                Some(Addressed {
                    link_id: &link.link_id,
                    status: &mut link.status,
                    settles_at: &mut link.settles_at,
                    updated_at: &mut link.updated_at,
                    flows: &mut link.flows,
                    module_flow: &mut link.module_flow,
                    revision: &mut link.revision,
                })
            }
            Holder::InboundExternal => {
                let link = self.find_inbound_external_link_mut(gateway_id, link_id)?;
                Some(Addressed {
                    link_id: &link.link_id,
                    status: &mut link.status,
                    settles_at: &mut link.settles_at,
                    updated_at: &mut link.updated_at,
                    flows: &mut link.flows,
                    module_flow: &mut link.module_flow,
                    revision: &mut link.revision,
                })
            }
            Holder::OutboundExternal => {
                let link = self.find_outbound_external_link_mut(gateway_id, link_id)?;
                Some(Addressed {
                    link_id: &link.link_id,
                    status: &mut link.status,
                    settles_at: &mut link.settles_at,
                    updated_at: &mut link.updated_at,
                    flows: &mut link.flows,
                    module_flow: &mut link.module_flow,
                    revision: &mut link.revision,
                })
            }
        }
    }
}
