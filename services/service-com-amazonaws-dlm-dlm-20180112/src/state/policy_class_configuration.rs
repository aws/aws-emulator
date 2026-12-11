// SPDX-License-Identifier: CC0-1.0

//! The configuration parameter the model gives to a MultiAvailabilityZone policy
//! ALONE, and where one request may state it — beside WHERE a create of a policy
//! of that class states its parameters at all
//! ([`policy_details_structure_violation`]).
//!
//! `CrossRegionCopyConfiguration` is documented "[MultiAvailabilityZone policies
//! only] Specifies cross-Region copy settings for the policy"
//! (`smithy_query(query="doc", shape="CreateLifecyclePolicyRequest",
//! member="CrossRegionCopyConfiguration")`), and the sibling member a policy of
//! any other kind states instead carries the other half of the same sentence:
//! `CrossRegionCopyTargets` is "[Default policies only] ...
//! [MultiAvailabilityZone policies only] Use `CrossRegionCopyConfiguration`
//! instead". So the parameter belongs to the kind of policy
//! [`super::MULTI_AVAILABILITY_ZONE_POLICY_CLASS`] names, which is the class a
//! create states and no update can change.
//!
//! The rule is the one the `[Default policies only]` parameters follow
//! ([`super::DefaultPolicyOnlyRequest::violation`]), read for this member's own
//! sentence: a request for a policy of another kind has nowhere to carry it and
//! no read of such a policy could report it, so stating it is refused rather than
//! dropped; and the member is declared BOTH at the request-body level and inside
//! `PolicyDetails`, so a request that may state the structure at all states it in
//! one place or the other — "either in the request body, or in the PolicyDetails
//! request structure, but not both" — and the record keeps the one copy
//! ([`super::EitherPlaceConfiguration`]) whichever place it came from. A CREATE of
//! a policy of this class may state no structure at all
//! ([`policy_details_structure_violation`]), so the request body is the one place
//! it has; an update of one states either.
//!
//! Both write paths judge it before their first write, so a refused request mints
//! no policy and leaves a stored one exactly as it was.

use super::*;

/// The member's own wire name, which is how a refusal names it.
pub const CROSS_REGION_COPY_CONFIGURATION_MEMBER: &str = "CrossRegionCopyConfiguration";

/// How a refusal names the kind of policy this parameter belongs to:
/// `PolicyClassValues`' one class "Creates a MultiAvailabilityZone policy", so
/// that is what such a policy is called.
const MULTI_AVAILABILITY_ZONE_POLICY_KIND: &str = "MultiAvailabilityZone";

/// Why Amazon Data Lifecycle Manager refuses the configuration STRUCTURE a
/// create carries for a policy of this class, or `None` when the request states
/// that policy's parameters where such a policy takes them.
///
/// `CreateLifecyclePolicyRequest$PolicyDetails` says WHERE each kind of policy
/// states its parameters, and for this class it names one place and rules the
/// structure out: "If you create a MultiAvailabilityZone policy, specify the
/// request parameters in the request body. You can't use the PolicyDetails
/// request structure" (`smithy_query(query="doc",
/// shape="CreateLifecyclePolicyRequest", member="PolicyDetails")`). So a create
/// of such a policy states its parameters in the request body alone: it is
/// complete carrying no structure, and one carrying a structure is refused for
/// it — the parameter the caller has to drop — rather than for whatever the
/// structure happens to state, which is no help to a caller that may state none
/// of it. Refused before anything is stored, so no policy of the class is left
/// holding a structure no request for one may state.
///
/// The sentence is `CreateLifecyclePolicy`'s own: `UpdateLifecyclePolicyRequest$
/// PolicyDetails` carries no such paragraph ("The configuration of the lifecycle
/// policy. You cannot update the policy type or the resource type"), so an update
/// of a policy of the class states a replacement structure like any other.
pub fn policy_details_structure_violation(
    multi_availability_zone: bool,
    details: Option<&PolicyDetails>,
) -> Option<InvalidRequestException> {
    (multi_availability_zone && details.is_some()).then(|| {
        super::parameters_not_supported_for_kind(
            &[POLICY_DETAILS_MEMBER.to_string()],
            MULTI_AVAILABILITY_ZONE_POLICY_KIND,
        )
    })
}

/// Where ONE request states the `[MultiAvailabilityZone policies only]`
/// parameter, beside whether the policy it writes is one.
#[derive(Debug, Clone, Copy, Default)]
pub struct MultiAvailabilityZoneOnlyRequest<'details> {
    /// Whether the policy this request creates or updates carries the
    /// MultiAvailabilityZone class — the kind of policy the parameter belongs to.
    /// The write path states it, because only it knows the class: a create reads
    /// it off the request's `PolicyClass` and an update off the policy it
    /// addresses, whose class it cannot change (`UpdateLifecyclePolicyRequest`
    /// declares no `PolicyClass` member).
    pub multi_availability_zone: bool,
    /// Whether the request BODY states the parameter.
    pub body: bool,
    /// The configuration structure this request carries, which is the other place
    /// the parameter may be stated in.
    pub details: Option<&'details PolicyDetails>,
}

impl MultiAvailabilityZoneOnlyRequest<'_> {
    /// Why Amazon Data Lifecycle Manager refuses what this request states for the
    /// parameter, or `None` when it states it somewhere such a policy carries it.
    pub fn violation(&self) -> Option<InvalidRequestException> {
        let in_details = self
            .details
            .is_some_and(|details| details.cross_region_copy_configuration.is_some());
        if !self.multi_availability_zone {
            let mut refused: Vec<String> = Vec::new();
            if self.body {
                refused.push(CROSS_REGION_COPY_CONFIGURATION_MEMBER.to_string());
            }
            if in_details {
                refused.push(policy_details_member(
                    CROSS_REGION_COPY_CONFIGURATION_MEMBER,
                ));
            }
            return (!refused.is_empty()).then(|| {
                super::parameters_supported_for_one_kind_only(
                    &refused,
                    MULTI_AVAILABILITY_ZONE_POLICY_KIND,
                )
            });
        }
        // Stated in both places: the alternative-places rule, named by the body
        // member the caller used, exactly as the `[Default policies only]`
        // parameters state it.
        (self.body && in_details).then(|| {
            configuration_stated_twice(&[CROSS_REGION_COPY_CONFIGURATION_MEMBER.to_string()])
        })
    }
}
