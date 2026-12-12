// SPDX-License-Identifier: CC0-1.0

//! The one application of a flow-configuration change to a link.
//!
//! `PutLinkFlows` addresses a link through the gateway it is on, which is how
//! every link this store holds is addressed, whichever kind of link it is
//! ([`Addressed`](super::addressed_link::Addressed) resolves it and states the
//! rules every change to a link follows). A change to the flows one of them runs
//! follows those rules: the precondition the caller presents has to be the link's
//! current one, a link that has stopped where nothing moves it from has no flows
//! left to configure, the whole configuration is replaced, and the link serves its
//! prior flows until the change commits. So the application lives here once, and
//! the handler states the rules rather than repeating them three times.

use std::time::SystemTime;

use crate::ops::types::Flow;

use super::ComAmazonawsRtbfabricRtbfabricState;

/// What an accepted flow-configuration change leaves to report.
#[derive(Debug, Clone)]
pub struct FlowsAccepted {
    /// The link the change was accepted on.
    pub link_id: String,
    /// The status the link now stands in: `PENDING_UPDATE` for a link that was
    /// carrying traffic, since the change applies while it keeps serving its
    /// prior flows, and otherwise the status the link's own lifecycle owes it.
    pub status: String,
}

/// Why a flow-configuration change was not accepted.
#[derive(Debug, Clone)]
pub enum FlowsRefused {
    /// The addressed gateway holds no link of that id, of any kind.
    NotFound,
    /// The link has stopped where nothing moves it from, so it has no flows left
    /// to configure: carries the words the refusal states.
    Terminal(String),
    /// The precondition presented is not the link's current one: carries the
    /// words the refusal states.
    StaleLockToken(String),
}

/// What the words of a stale-precondition refusal are: the link and the gateway
/// the call addressed, and what the caller does about it. The token itself is
/// never echoed — a caller that presented a stale one learns the current one by
/// reading the link, not from the refusal.
fn stale_lock_token_message(link_id: &str, gateway_id: &str) -> String {
    format!(
        "the lockToken presented for link {link_id} on gateway {gateway_id} is not the link's \
         current one: read the link again and retry with the lockToken it reports"
    )
}

impl ComAmazonawsRtbfabricRtbfabricState {
    /// Accept the flow configuration `flows` on the link `link_id` addressed
    /// through the gateway `gateway_id`, whichever kind of link that is.
    ///
    /// `presented_lock_token` is the concurrency precondition the caller read
    /// from that link. Nothing is written unless the change is accepted.
    pub fn accept_link_flows(
        &mut self,
        gateway_id: &str,
        link_id: &str,
        presented_lock_token: &str,
        flows: Vec<Flow>,
        now: SystemTime,
    ) -> Result<FlowsAccepted, FlowsRefused> {
        let mut addressed = self
            .addressed_link(gateway_id, link_id)
            .ok_or(FlowsRefused::NotFound)?;
        addressed
            .refuse_if_terminal(gateway_id)
            .map_err(FlowsRefused::Terminal)?;
        // The precondition: the token the caller read has to be the one the link
        // stands at now. It is checked AFTER the retry of an accepted change is
        // answered — a retry reports the update it started rather than being
        // measured against a precondition its own change made stale — and BEFORE
        // anything is written, so a refused call changes nothing.
        if !addressed.lock_token_is_current(presented_lock_token) {
            return Err(FlowsRefused::StaleLockToken(stale_lock_token_message(
                addressed.link_id,
                gateway_id,
            )));
        }

        // `flows` is required and states the WHOLE configuration, so what it
        // carries replaces whatever the link had taken — the empty list included,
        // which is what removes every flow. It is held as the configuration
        // awaiting the link and put in service when the link is, so a reader sees
        // the flows actually running until the change commits.
        addressed.flows.accept(flows);
        let link_id = addressed.link_id.to_string();
        let status = addressed.accepted(now);
        Ok(FlowsAccepted { link_id, status })
    }

    /// The concurrency precondition the link `link_id` on the gateway
    /// `gateway_id` stands at, whichever kind of link it is; `None` when that
    /// gateway holds no link of that id.
    ///
    /// What every read of a link hands out, and what a conditional write presents
    /// back.
    pub fn link_lock_token(&self, gateway_id: &str, link_id: &str) -> Option<String> {
        if let Some(link) = self.find_link(gateway_id, link_id) {
            Some(link.lock_token())
        } else if let Some(link) = self.find_inbound_external_link(gateway_id, link_id) {
            Some(link.lock_token())
        } else {
            self.find_outbound_external_link(gateway_id, link_id)
                .map(|link| link.lock_token())
        }
    }

    /// The status the link `link_id` on the gateway `gateway_id` stands in,
    /// whichever kind of link it is; `None` when that gateway holds no link of
    /// that id.
    pub fn link_status(&self, gateway_id: &str, link_id: &str) -> Option<String> {
        if let Some(link) = self.find_link(gateway_id, link_id) {
            Some(link.status.clone())
        } else if let Some(link) = self.find_inbound_external_link(gateway_id, link_id) {
            Some(link.status.clone())
        } else {
            self.find_outbound_external_link(gateway_id, link_id)
                .map(|link| link.status.clone())
        }
    }
}
