// SPDX-License-Identifier: CC0-1.0

//! The license endpoints this emulator holds, and what the clock owes each one.
//!
//! A license endpoint is the one resource of this API that hangs off nothing: its paths
//! carry no parent id (`/2023-10-12/license-endpoints`, `/2023-10-12/license-endpoints/
//! {licenseEndpointId}`), so it belongs to the account rather than to a farm, and it is
//! stored beside the farms instead of inside one
//! ([`ComAmazonawsDeadlineDeadlineState::license_endpoints`]).
//!
//! Two of its transitions are the CLOCK's rather than any call's, which is why they live
//! here with the record instead of in a handler:
//!
//! * `CreateLicenseEndpoint` answers with an endpoint the service is still standing up, so
//!   it is created in the NON-TERMINAL [`LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS`] and
//!   reaches [`LICENSE_ENDPOINT_STATUS_READY`] [`LICENSE_ENDPOINT_READY_AFTER`] later;
//! * `DeleteLicenseEndpoint` starts a removal, so the endpoint carries
//!   [`LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS`] and is gone
//!   [`LICENSE_ENDPOINT_REMOVED_AFTER`] later — which is what the modelled
//!   `DELETE_IN_PROGRESS` status is for: a read between the delete and the removal reports
//!   it.
//!
//! Neither span is ever slept for: the due instant is stored and compared on read
//! ([`LicenseEndpoint::settle_status`],
//! [`ComAmazonawsDeadlineDeadlineState::settle_license_endpoints`]), exactly as the fleet's
//! own `CREATE_IN_PROGRESS -> ACTIVE` move is ([`super::Fleet::settle_status`]). Applying a
//! move that was already due is REPORTING, not mutating: it was owed at that instant
//! whether or not anybody called.
//!
//! WHERE such an endpoint is announced — the `dnsName` a read reports — is the one concern
//! beside the record, and it lives in [`super::license_endpoint_dns`]; WHICH published
//! products it meters licences for is the other, and it lives in
//! [`super::license_endpoint_products`].

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant, SystemTime};

use super::ComAmazonawsDeadlineDeadlineState;

/// `LicenseEndpointStatus` a license endpoint carries while the service is standing it up.
///
/// From `smithy_query(query="shape", shape="LicenseEndpointStatus")`: `CREATE_IN_PROGRESS`,
/// `DELETE_IN_PROGRESS`, `READY`, `NOT_READY`.
pub const LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

/// `LicenseEndpointStatus` a license endpoint reaches once it is serving licences.
pub const LICENSE_ENDPOINT_STATUS_READY: &str = "READY";

/// `LicenseEndpointStatus` a license endpoint carries between the delete that asked for its
/// removal and the removal itself.
pub const LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS: &str = "DELETE_IN_PROGRESS";

/// How long after `CreateLicenseEndpoint` the endpoint's
/// `CREATE_IN_PROGRESS -> READY` transition comes due.
///
/// `CreateLicenseEndpoint` answers with an endpoint in a NON-TERMINAL status, so reaching
/// `READY` is owed by the clock rather than by any later call. AWS documents no duration for
/// it, so this is the emulator's chosen span — the same one the fleet's own stand-up takes
/// ([`super::FLEET_ACTIVE_AFTER`]): a caller that reads the endpoint straight back still
/// observes `CREATE_IN_PROGRESS`.
pub const LICENSE_ENDPOINT_READY_AFTER: Duration = Duration::from_secs(3);

/// How long after `DeleteLicenseEndpoint` the endpoint is gone.
///
/// The delete answers at once and the endpoint is taken away afterwards, which is the only
/// thing `DELETE_IN_PROGRESS` can describe. AWS documents no duration for it either, so the
/// span is the emulator's own and matches [`LICENSE_ENDPOINT_READY_AFTER`].
pub const LICENSE_ENDPOINT_REMOVED_AFTER: Duration = Duration::from_secs(3);

/// How many license endpoints this emulator holds at once. See [`super::MAX_FARMS`] for why
/// each level of this store carries a maximum.
pub const MAX_LICENSE_ENDPOINTS: usize = 500;

/// The status message a license endpoint with no condition to report carries.
///
/// `statusMessage` reports a CONDITION qualifying the endpoint's status, not the status
/// itself — the status travels in its own member — so a service that has nothing to qualify
/// states that it has nothing: AWS answers this one sentence, fixed text with no variable
/// part, for such an endpoint. Every endpoint this emulator stores is one: its statuses
/// describe the stand-up, the ready state and the removal, and nothing here puts an endpoint
/// into a condition beyond them.
pub const LICENSE_ENDPOINT_NO_STATUS_MESSAGE: &str = "No status message provided.";

/// A persisted license endpoint, as `CreateLicenseEndpoint` stored it.
#[derive(Debug, Clone)]
pub struct LicenseEndpoint {
    pub license_endpoint_id: String,
    pub vpc_id: String,
    pub subnet_ids: Vec<String>,
    pub security_group_ids: Vec<String>,
    pub status: String,
    pub tags: HashMap<String, String>,
    /// The interface VPC endpoint this service stood up for the endpoint, and the endpoint
    /// service behind it: the identity the `dnsName` a read announces is composed out of
    /// ([`super::license_endpoint_dns_name`]). Minted with the endpoint, so the name it is
    /// announced at is its own and stays put for its whole lifecycle.
    pub interface: super::LicenseEndpointInterface,
    /// The published products this endpoint meters licences for, each named by the
    /// `productId` of a row of this service's own catalog. Stored as a SET because
    /// `PutMeteredProduct` is `@idempotent` — metering a product the endpoint already meters
    /// changes nothing — and reported in the catalog's published order
    /// ([`super::LicenseEndpoint::metered_product_ids`]).
    pub metered_products: BTreeSet<String>,
    /// When the endpoint was created. Nothing in the model reports it; it is what orders the
    /// listing (oldest first), so a page token names one place in a stable sequence.
    pub created_at: SystemTime,
    /// When the clock-owed `CREATE_IN_PROGRESS -> READY` move comes due; `None` once it has
    /// been materialised. See [`LICENSE_ENDPOINT_READY_AFTER`].
    pub ready_due_at: Option<Instant>,
    /// When the clock-owed removal comes due; `None` while no delete has asked for one. See
    /// [`LICENSE_ENDPOINT_REMOVED_AFTER`].
    pub removed_due_at: Option<Instant>,
}

impl LicenseEndpoint {
    /// The endpoint `CreateLicenseEndpoint` stores for the request's own members: it is
    /// still being stood up, so it carries [`LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS`]
    /// and the instant its `READY` move comes due.
    ///
    /// `interface` is the interface VPC endpoint and endpoint service the create provisioned
    /// for it ([`ComAmazonawsDeadlineDeadlineState::mint_license_endpoint_interface`]), which
    /// is what the announced `dnsName` names.
    pub fn new(
        license_endpoint_id: String,
        vpc_id: String,
        subnet_ids: Vec<String>,
        security_group_ids: Vec<String>,
        tags: HashMap<String, String>,
        interface: super::LicenseEndpointInterface,
    ) -> Self {
        Self {
            license_endpoint_id,
            vpc_id,
            subnet_ids,
            security_group_ids,
            status: LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS.to_string(),
            tags,
            interface,
            metered_products: BTreeSet::new(),
            created_at: SystemTime::now(),
            ready_due_at: Some(Instant::now() + LICENSE_ENDPOINT_READY_AFTER),
            removed_due_at: None,
        }
    }

    /// Materialise the `CREATE_IN_PROGRESS -> READY` move the clock already made due.
    ///
    /// An endpoint a delete has taken hold of is left where it is: its next move is its
    /// removal, not a stand-up it will never finish.
    pub fn settle_status(&mut self) {
        if self.removed_due_at.is_some() {
            return;
        }
        if let Some(due) = self.ready_due_at {
            if Instant::now() >= due {
                self.status = LICENSE_ENDPOINT_STATUS_READY.to_string();
                self.ready_due_at = None;
            }
        }
    }

    /// Whether the clock has made this endpoint's removal due, so a read answers as if it
    /// were already gone — which it is, as of that instant.
    pub fn removal_due(&self) -> bool {
        self.removed_due_at
            .is_some_and(|due| Instant::now() >= due)
    }

    /// Take hold of this endpoint for `DeleteLicenseEndpoint`.
    ///
    /// The operation is `@idempotent`, so a repeated delete of an endpoint already being
    /// removed changes nothing — it does not push the removal further out, and the endpoint
    /// disappears when the FIRST delete's span is up.
    pub fn begin_deletion(&mut self) {
        if self.removed_due_at.is_some() {
            return;
        }
        self.status = LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS.to_string();
        self.ready_due_at = None;
        self.removed_due_at = Some(Instant::now() + LICENSE_ENDPOINT_REMOVED_AFTER);
    }

    /// The DNS name a read of this endpoint announces, for a call signed for `region` answered
    /// by an emulator served at `served_base`: the regional name of the interface VPC endpoint
    /// it stands behind ([`super::license_endpoint_dns_name`]).
    ///
    /// The ONE source of the member, so every reader of this endpoint announces one name for it.
    pub fn dns_name(&self, region: &str, served_base: &str) -> String {
        super::license_endpoint_dns_name(&self.interface, region, served_base)
    }

    /// The message a read reports beside the status.
    ///
    /// `GetLicenseEndpointResponse$statusMessage` is "the status message of the license
    /// endpoint" and the model REQUIRES it (`StatusMessage`, `@length 0..1024`), so a reply
    /// carries it whether or not the service has a condition to report about the endpoint —
    /// and which stage the endpoint is at is already reported in `status` beside it. An
    /// endpoint with no condition to report carries
    /// [`LICENSE_ENDPOINT_NO_STATUS_MESSAGE`], which is every endpoint this emulator stores:
    /// nothing here puts an endpoint into a condition beyond the stand-up, the ready state
    /// and the removal its own status names.
    ///
    /// The ONE source of the member for both readers — the single read and the listing's
    /// summary — so the two views cannot report different text for one endpoint.
    pub fn status_message(&self) -> String {
        LICENSE_ENDPOINT_NO_STATUS_MESSAGE.to_string()
    }

    /// This endpoint as the summary `ListLicenseEndpoints` pages, for a call signed for
    /// `region`.
    ///
    /// The ONE place a stored endpoint becomes a `LicenseEndpointSummary`, so the listing
    /// and the single read report the same values for it
    /// (`smithy_query(query="shape", shape="LicenseEndpointSummary")` declares all four
    /// members; the recorded listing carries the endpoint's `arn` beside them, which
    /// `smithy-model/LOCAL-ADDITIONS.md` states).
    pub fn summary(&self, region: &str) -> crate::ops::types::LicenseEndpointSummary {
        crate::ops::types::LicenseEndpointSummary {
            license_endpoint_id: Some(self.license_endpoint_id.clone()),
            status: Some(self.status.clone()),
            status_message: Some(self.status_message()),
            vpc_id: Some(self.vpc_id.clone()),
            arn: self.arn(region),
        }
    }
}

impl ComAmazonawsDeadlineDeadlineState {
    /// Materialise everything the clock owes the stored license endpoints: an endpoint whose
    /// removal is due is taken away, and every one that remains settles its own status.
    ///
    /// The client tokens of the endpoints removed here are released with them
    /// ([`Self::forget_resources`]), so the idempotency record cannot outlive the resources
    /// it describes, and each removed id is remembered
    /// ([`Self::remember_removed_license_endpoint`]) so a delete that names it again is
    /// answered as the retry it is.
    pub fn settle_license_endpoints(&mut self) {
        let removed: Vec<String> = self
            .license_endpoints
            .values()
            .filter(|endpoint| endpoint.removal_due())
            .map(|endpoint| endpoint.license_endpoint_id.clone())
            .collect();
        for license_endpoint_id in &removed {
            self.license_endpoints.remove(license_endpoint_id);
            self.remember_removed_license_endpoint(license_endpoint_id);
        }
        if !removed.is_empty() {
            self.forget_resources(&removed);
        }
        for endpoint in self.license_endpoints.values_mut() {
            endpoint.settle_status();
        }
    }

    /// Record that this emulator has removed the license endpoint `license_endpoint_id`
    /// named.
    ///
    /// Bounded on purpose: a caller that creates and deletes endpoints in a loop must not be
    /// able to grow this record without limit, so at the cap the OLDEST id is dropped.
    /// Dropping one costs that caller only the retry-tolerance of a delete it made
    /// [`MAX_LICENSE_ENDPOINTS`] deletes ago; it never affects a stored endpoint.
    fn remember_removed_license_endpoint(&mut self, license_endpoint_id: &str) {
        if self
            .removed_license_endpoints
            .iter()
            .any(|removed| removed == license_endpoint_id)
        {
            return;
        }
        self.removed_license_endpoints
            .push_back(license_endpoint_id.to_string());
        while self.removed_license_endpoints.len() > MAX_LICENSE_ENDPOINTS {
            self.removed_license_endpoints.pop_front();
        }
    }

    /// Whether this emulator has already removed the license endpoint
    /// `license_endpoint_id` names, which is what tells a REPEATED delete from a delete of
    /// an endpoint this account never held.
    pub fn license_endpoint_was_removed(&self, license_endpoint_id: &str) -> bool {
        self.removed_license_endpoints
            .iter()
            .any(|removed| removed == license_endpoint_id)
    }

    /// The license endpoint `license_endpoint_id` names, with everything the clock owes it
    /// already materialised: `None` for an endpoint this emulator never held and for one
    /// whose removal is due, which is gone as of this instant.
    pub fn settled_license_endpoint(
        &mut self,
        license_endpoint_id: &str,
    ) -> Option<&LicenseEndpoint> {
        self.settle_license_endpoints();
        self.license_endpoints.get(license_endpoint_id)
    }

    /// Every license endpoint this emulator holds, each settled the same way, oldest first
    /// with the id breaking a tie so paging over them is stable.
    pub fn settled_license_endpoints(&mut self) -> Vec<LicenseEndpoint> {
        self.settle_license_endpoints();
        let mut endpoints: Vec<LicenseEndpoint> =
            self.license_endpoints.values().cloned().collect();
        endpoints.sort_by(|left, right| {
            (left.created_at, &left.license_endpoint_id)
                .cmp(&(right.created_at, &right.license_endpoint_id))
        });
        endpoints
    }

    /// The license endpoint `license_endpoint_id` names, exactly as stored.
    ///
    /// The plain lookup, beside [`settled_license_endpoint`](Self::settled_license_endpoint):
    /// a call about an endpoint's TAGS is about neither its stand-up nor its removal, so it
    /// asks whether the endpoint is here without settling what the clock owes it — the same
    /// reading a tagging call makes of a job ([`Self::job`]).
    pub fn license_endpoint(&self, license_endpoint_id: &str) -> Option<&LicenseEndpoint> {
        self.license_endpoints.get(license_endpoint_id)
    }

    /// Start the removal of the license endpoint `license_endpoint_id` names, as
    /// `DeleteLicenseEndpoint` asks for it. `false` when this emulator holds no such
    /// endpoint.
    pub fn begin_license_endpoint_deletion(&mut self, license_endpoint_id: &str) -> bool {
        match self.license_endpoints.get_mut(license_endpoint_id) {
            Some(endpoint) => {
                endpoint.begin_deletion();
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Modelled `@length` bounds of `StatusMessage`, the target of `statusMessage`
    /// (`len 0..1024`), from `smithy_query(query="shape", shape="StatusMessage")`.
    const MAX_STATUS_MESSAGE: usize = 1024;

    /// An endpoint stored with the ids a request carried, for a test that drives the record
    /// rather than the wire.
    fn endpoint(license_endpoint_id: &str) -> LicenseEndpoint {
        LicenseEndpoint::new(
            license_endpoint_id.to_string(),
            "vpc-0123456789abcdef0".to_string(),
            vec!["subnet-0123456789abcdef0".to_string()],
            vec!["sg-0123456789abcdef0".to_string()],
            HashMap::new(),
            ComAmazonawsDeadlineDeadlineState::default().mint_license_endpoint_interface(),
        )
    }

    /// A fresh endpoint is in the non-terminal status, and nothing it reports contradicts
    /// that status.
    #[test]
    fn a_fresh_endpoint_is_being_created_and_is_not_removed() {
        let stored = endpoint("le-0123456789abcdef0123456789abcdef");
        assert_eq!(
            stored.status, LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS,
            "expected a fresh endpoint to be {LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS}, \
             got {:?}",
            stored.status
        );
        assert!(
            !stored.removal_due(),
            "expected a fresh endpoint to have no removal due, got {stored:?}"
        );
        assert!(
            stored.ready_due_at.is_some(),
            "expected a fresh endpoint to owe its READY move, got {stored:?}"
        );
    }

    /// RULE: the status message states that there is no condition to report, whatever status
    /// the endpoint carries, and the summary reports the very same text the single read does.
    ///
    /// The rows are every status this emulator puts an endpoint in, because the rule
    /// generalises over the status: the member qualifies a status, it does not restate one.
    #[test]
    fn the_status_message_states_that_there_is_no_condition_to_report() {
        let cases = [
            LICENSE_ENDPOINT_STATUS_CREATE_IN_PROGRESS,
            LICENSE_ENDPOINT_STATUS_READY,
            LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS,
        ];
        let region = "us-east-1";
        for case in cases {
            let mut stored = endpoint("le-0123456789abcdef0123456789abcdef");
            stored.status = case.to_string();
            let message = stored.status_message();
            assert_eq!(
                message, LICENSE_ENDPOINT_NO_STATUS_MESSAGE,
                "case {case:?}: expected {LICENSE_ENDPOINT_NO_STATUS_MESSAGE:?}, got \
                 {message:?}"
            );
            assert!(
                message.len() <= MAX_STATUS_MESSAGE,
                "case {case:?}: expected a message within 0..{MAX_STATUS_MESSAGE} \
                 characters, got {message:?}"
            );
            let summary = stored.summary(region);
            assert_eq!(
                (summary.status, summary.status_message),
                (Some(case.to_string()), Some(message.clone())),
                "case {case:?}: expected the summary to carry the status and the message \
                 the read reports, got {:?}",
                stored.summary(region)
            );
        }
    }

    /// A delete takes hold of the endpoint once: the status moves, a removal comes due, and
    /// a repeated delete leaves that due instant exactly where the first one put it.
    #[test]
    fn a_repeated_delete_does_not_push_the_removal_out() {
        let mut stored = endpoint("le-0123456789abcdef0123456789abcdef");
        stored.begin_deletion();
        let first_due = stored.removed_due_at;
        assert_eq!(
            stored.status, LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS,
            "expected a deleted endpoint to be {LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS}, \
             got {:?}",
            stored.status
        );
        assert!(
            first_due.is_some() && stored.ready_due_at.is_none(),
            "expected the removal to be due and the stand-up dropped, got {stored:?}"
        );

        stored.begin_deletion();
        assert_eq!(
            stored.removed_due_at, first_due,
            "expected the second delete to leave the removal where the first put it, got \
             {stored:?}"
        );

        // A settle of an endpoint being removed does not report it as ready: its next move
        // is the removal.
        stored.settle_status();
        assert_eq!(
            stored.status, LICENSE_ENDPOINT_STATUS_DELETE_IN_PROGRESS,
            "expected a settle to leave a deleting endpoint alone, got {:?}",
            stored.status
        );
    }
}
