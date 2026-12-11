// SPDX-License-Identifier: CC0-1.0

//! The Amazon Resource Name this service REPORTS for a resource it holds.
//!
//! Every resource of this API is addressed by an ARN whose resource field is the
//! hierarchical path the model's own URIs nest the resource under — `farm/<farmId>`,
//! `farm/<farmId>/fleet/<fleetId>`, `farm/<farmId>/fleet/<fleetId>/worker/<workerId>` — so
//! an answer that reports a resource reports that ARN, and a client can tag it, name it in a
//! policy or cross-reference it without re-deriving one from the ids.
//!
//! This is the WRITING side of the one ARN form this service has; the READING side — which
//! resource an ARN a tagging call carries names — is `super::tags`. Both spell the vendor
//! field with [`super::ARN_NAMESPACE`] and the segments with the same
//! `super::RESOURCE_TYPE_*` constants, so an ARN this service hands out is an ARN it then
//! resolves back to the resource it was built for.
//!
//! The partition, Region and account are the emulator's: one partition ([`ARN_PARTITION`]),
//! the Region the request was signed for (`super::request_region`, which every other
//! Region-stamped answer of this service reads) and the one account this emulator presents
//! (`::engine::emulator_account_id`).

/// The partition field of the ARNs this emulator reports.
///
/// This emulator presents one partition: its resources are reached through its own endpoint
/// in whatever Region a request is signed for, and nothing here is in a government, China or
/// isolated partition.
pub const ARN_PARTITION: &str = "aws";

/// The ARN of the resource whose hierarchical path is `resource`, in `region`.
///
/// The one place an ARN of this service is built: the fixed `arn:<partition>:deadline:`
/// prefix, the Region the request named, the account this emulator presents, and the
/// resource path its caller composed out of the `super::RESOURCE_TYPE_*` segments.
pub fn resource_arn(region: &str, resource: &str) -> String {
    format!(
        "arn:{ARN_PARTITION}:{}:{region}:{}:{resource}",
        super::ARN_NAMESPACE,
        ::engine::emulator_account_id()
    )
}

/// The resource path of the worker `worker_id` of the fleet `fleet_id` of the farm
/// `farm_id`, as the resource field of its ARN spells it.
///
/// The worker nests under its fleet and the fleet under its farm, exactly as the model's
/// path for the worker does
/// (`/2023-10-12/farms/{farmId}/fleets/{fleetId}/workers/{workerId}`), and each segment is
/// named by the constant the rest of this service names that level with.
pub fn worker_resource_path(farm_id: &str, fleet_id: &str, worker_id: &str) -> String {
    format!(
        "{}/{farm_id}/{}/{fleet_id}/{}/{worker_id}",
        super::RESOURCE_TYPE_FARM,
        super::RESOURCE_TYPE_FLEET,
        super::RESOURCE_TYPE_WORKER
    )
}

/// The ARN of the worker `worker_id` of the fleet `fleet_id` of the farm `farm_id`, in
/// `region`.
///
/// What [`super::Worker::arn`] answers for a STORED worker, reachable from the ids alone so
/// that an answer about a worker it does not hold a record in hand for — a registration's
/// own reply — names the same ARN every later read of that worker will.
pub fn worker_arn(region: &str, farm_id: &str, fleet_id: &str, worker_id: &str) -> String {
    resource_arn(region, &worker_resource_path(farm_id, fleet_id, worker_id))
}

impl super::Worker {
    /// This worker's own ARN, as an answer that reports the worker reports it.
    ///
    /// Built from the ids the worker is stored under and the Region the request naming it
    /// was signed for, so every reader of one worker reports one ARN for it.
    pub fn arn(&self, region: &str) -> String {
        worker_arn(region, &self.farm_id, &self.fleet_id, &self.worker_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ARN this service hands out is one it reads back: the workspace's own ARN parse
    /// resolves the fields, and the resource field is the nesting the tagging side matches
    /// a worker on.
    #[test]
    fn a_worker_arn_parses_back_into_its_own_fields() {
        let region = "eu-west-2";
        let farm_id = "farm-0123456789abcdef0123456789abcdef";
        let fleet_id = "fleet-0123456789abcdef0123456789abcdef";
        let worker_id = "worker-0123456789abcdef0123456789abcdef";
        let resource = worker_resource_path(farm_id, fleet_id, worker_id);
        let arn = resource_arn(region, &resource);
        let parsed = ::service_common::arn::parse_of(&arn, crate::state::ARN_NAMESPACE)
            .unwrap_or_else(|| panic!("expected {arn} to parse as an ARN of this service"));
        assert_eq!(
            (
                parsed.partition,
                parsed.region,
                parsed.account,
                parsed.resource
            ),
            (
                ARN_PARTITION,
                region,
                ::engine::emulator_account_id(),
                format!("farm/{farm_id}/fleet/{fleet_id}/worker/{worker_id}").as_str()
            ),
            "expected the ARN's own fields in {arn}"
        );
        assert_eq!(
            parsed.resource, resource,
            "expected the path the worker nests under in {arn}"
        );
    }
}
