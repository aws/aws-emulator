// SPDX-License-Identifier: CC0-1.0

//! The VERSIONS an IPAM prefix list resolver creates, and the outcome of the last one it
//! created.
//!
//! "Each version is a snapshot of what CIDRs matched your rules at that moment in time. The
//! version number increments every time the CIDR list changes due to infrastructure changes"
//! (`IpamPrefixListResolverVersion`, whose documented example numbers the resolver's own
//! "Initial State" version 1): a resolver that has become ACTIVE has taken that first
//! snapshot, so from then on it has a last version creation to report — "the status for the
//! last time a version was created" (`IpamPrefixListResolver$LastVersionCreationStatus`) and
//! "the status message for the last time a version was created" (`$LastVersionCreationStatusMessage`).
//!
//! The number a resolver's status message names comes from the store's own count of the
//! versions that resolver has created
//! ([`ComAmazonawsEc2Amazonec2State::ipam_prefix_list_resolver_versions`]), so the message is
//! built from state rather than written out by whoever reports it, and every reader of the
//! resolver — the describe, a modification and the delete's echo of the record it deleted —
//! answers the one stored outcome.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

/// The number of the FIRST version a resolver creates: the "Initial State (Version 1)" of the
/// example `IpamPrefixListResolverVersion` documents.
pub const FIRST_IPAM_PREFIX_LIST_RESOLVER_VERSION: i64 = 1;

/// The `IpamPrefixListResolverVersionCreationStatus` member a version creation that worked
/// reports: `success`
/// (`smithy_query(query="shape",shape="IpamPrefixListResolverVersionCreationStatus")`, whose
/// members are `pending`, `success` and `failure`).
pub const IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_SUCCESS: &str = "success";

/// The status message AWS words a version creation that worked with: the fixed sentence
/// "Successfully created version " and ".", around the number of the version that was
/// created.
///
/// The one wording site for this message, so the describe, a modification and the delete
/// cannot report one version creation differently.
pub fn ipam_prefix_list_resolver_version_created_message(version: i64) -> String {
    format!("Successfully created version {version}.")
}

impl ComAmazonawsEc2Amazonec2State {
    /// Create the next version of the resolver `resolver_id` names, and record the outcome on
    /// the resolver.
    ///
    /// The ONE writer of a resolver's version count and of the two members that report the
    /// last creation, so the status a reader sees and the version the message names cannot
    /// disagree. The count is the store's own
    /// ([`Self::ipam_prefix_list_resolver_versions`]), starting at
    /// [`FIRST_IPAM_PREFIX_LIST_RESOLVER_VERSION`]; nothing is written for a resolver this
    /// store does not hold.
    pub(super) fn create_ipam_prefix_list_resolver_version(&mut self, resolver_id: &str) {
        if !self.ipam_prefix_list_resolvers.contains_key(resolver_id) {
            return;
        }
        let version = self
            .ipam_prefix_list_resolver_versions
            .get(resolver_id)
            .map_or(FIRST_IPAM_PREFIX_LIST_RESOLVER_VERSION, |last| last + 1);
        self.ipam_prefix_list_resolver_versions
            .insert(resolver_id.to_string(), version);
        if let Some(resolver) = self.ipam_prefix_list_resolvers.get_mut(resolver_id) {
            resolver.last_version_creation_status =
                Some(IPAM_PREFIX_LIST_RESOLVER_VERSION_CREATION_SUCCESS.to_string());
            resolver.last_version_creation_status_message =
                Some(ipam_prefix_list_resolver_version_created_message(version));
        }
    }

    /// Apply the move the clock owes a CREATED resolver, as of `now`: the resolver reaches
    /// [`IPAM_STATE_CREATE_COMPLETE`] and CREATES its first version.
    ///
    /// A resolver that has come up has snapshotted what its rules match, so the version it
    /// created is part of what its creation settling MEANS rather than something a later call
    /// has to ask for — which is why the two happen together here, from
    /// [`Self::materialize_due_transitions`], its one caller. The counterpart of
    /// [`Self::complete_ipam_prefix_list_resolver_target_creation`], which synchronizes the
    /// prefix list as it settles a TARGET's creation for the same reason.
    pub(super) fn materialize_due_ipam_prefix_list_resolver_creations(&mut self, now: Instant) {
        let due: Vec<String> = self
            .ipam_prefix_list_resolver_create_complete_at
            .iter()
            .filter(|(_, due_at)| now >= **due_at)
            .map(|(resolver_id, _)| resolver_id.clone())
            .collect();
        for resolver_id in due {
            // The transition is applied once; nothing is owed on this resolver any more.
            self.ipam_prefix_list_resolver_create_complete_at
                .remove(&resolver_id);
            let settles = self
                .ipam_prefix_list_resolvers
                .get_mut(&resolver_id)
                .filter(|resolver| {
                    resolver.state.as_deref() == Some(IPAM_STATE_CREATE_IN_PROGRESS)
                })
                .map(|resolver| {
                    resolver.state = Some(IPAM_STATE_CREATE_COMPLETE.to_string());
                })
                .is_some();
            if settles {
                self.create_ipam_prefix_list_resolver_version(&resolver_id);
            }
        }
    }
}
