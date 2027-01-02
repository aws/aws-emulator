// SPDX-License-Identifier: CC0-1.0

//! Which resource set a stored subscription may hold, and how a change to it is refused.
//!
//! A subscription's `resourceArns` is not a free-form list: it is `@required` with
//! `@length(min: 1, max: 10)` on every shape that carries it
//! (`smithy_query(query="shape", shape="Subscription,ResourceArns")`), so a subscription
//! always covers at least one resource, and for one plan family the composition is
//! documented too — "For subscriptions in the CloudFront plan family, the associated
//! resources must always include exactly one Amazon CloudFront distribution and exactly
//! one WAF web ACL. You cannot remove these required resources."
//! (`smithy_query(query="doc", shape="DisassociateResourcesFromSubscription")`).
//!
//! That composition is a rule about the SET a subscription covers, and the multiplicity it
//! states is EXACT rather than a floor, so a set naming a second resource of a required
//! kind is as far outside it as one naming none. It holds from the moment the subscription
//! exists: the set a `CreateSubscription` request names is admitted only when it provides
//! exactly one resource of every kind its plan family requires ([`composition_refusal`]),
//! the same question the set a later change would leave behind is weighed on. A record
//! minted over a set its own family's composition does not admit would otherwise be one no
//! change to its resources could ever be applied to.
//!
//! So a request that changes the set is weighed against the set it would LEAVE BEHIND
//! rather than against the resources it names — a subscription may lose any resource of a
//! kind its family does not require, and may grow by any resource of such a kind while the
//! set it would end up with still fits the modelled list, while the one resource of each
//! required kind it covers can neither be dropped nor joined by a second of its kind. It is
//! admitted only when the subscription would still cover exactly one resource of every kind
//! its plan family requires and at least one resource at all,
//! and only while the subscription's own state admits a change — "The subscription must be
//! in an active state that is not pending other changes"
//! (`smithy_query(query="doc", shape="AssociateResourcesToSubscription")`), and
//! "`SYNC_IN_PROGRESS` — A change is being applied to the subscription. Wait for the
//! operation to complete before making additional changes."
//! (`smithy_query(query="doc", shape="Status")`). A request the record's own pending change
//! refuses is the modelled `ConflictException` (HTTP 409), the one `UpdateSubscription`
//! already answers; everything else is the modelled business-rule refusal
//! `ValidationException` (HTTP 400, "The request failed a business rule validation … or the
//! subscription might not be in the required state for this operation"). Either way the
//! stored set is left alone.
//!
//! Because the answer is about that resulting set, a removal that names a resource the
//! subscription does not cover takes nothing off it: such a name makes no difference to the
//! set, so it is IGNORED rather than refused, and a request naming nothing the subscription
//! covers leaves the stored set itself as the set it leaves behind — which is why
//! [`plan_resource_removal`] hands back a set equal to the stored one and the caller writes
//! only when the two differ. And a removal the resulting set does not admit is a statement
//! about the PLAN the subscription is on rather than about any one resource, so it is
//! refused exactly as a resource set the plan tier does not cover is, through the one
//! constructor that owns that refusal class
//! ([`super::resource_eligibility::resources_incompatible_with_plan_tier`]).
//!
//! Which ARN names a CloudFront distribution and which names a WAF web ACL is read
//! through [`super::resource_eligibility`]'s own classification, so this crate places a
//! resource ARN in exactly one place. WHICH resource an ARN names is read in exactly one
//! place too ([`super::resource_identity`]): a resource field writes its type and its id
//! with either separator AWS uses, so the two spellings name one resource, and every
//! comparison below — what a subscription already covers, what an addition would add, what
//! a removal takes off, and which resource another subscription holds — is made on that
//! reading rather than on the text of the entry. Whether the subscription's own state admits
//! a change
//! at all is stated once in the same spirit: `state_admits_a_resource_change` answers it
//! for either direction, so a growing and a shrinking resource set are never weighed against
//! two different readings of the same record — and the half of that question that is about
//! the record's STATUS is [`super::subscription_change_admission`]'s, which every operation
//! that changes a subscription asks, so this module holds no second reading of it either.

use super::plan_catalog::is_cloudfront_plan_family;
use super::resource_eligibility::{
    distribution_id, names_a_web_acl, resources_incompatible_with_plan_tier,
};
// The sentence the refusal above carries is not worded here, so nothing in this module's
// own code reads it; the checks at the foot of the file assert against the crate's one
// wording of it.
#[cfg(test)]
use super::resource_eligibility::resources_incompatible_with_plan_tier_message;
use super::resource_identity::names_the_same_resource;
use super::subscription_change_admission::{
    admits as status_admits_change, refusal as status_admission_refusal, SubscriptionChange,
    CHANGE_ADMITTING_STATUS,
};
use super::{
    pending_change_refusal, scheduled_change_pending, Status, SubscriptionRecord,
    MAX_SUBSCRIPTION_RESOURCES,
};
use crate::ops::types::{ConflictException, ValidationException};

/// The status in which a subscription's resource set may be changed: the one in which
/// "resources are covered by flat-rate pricing" (`smithy_query(query="doc",
/// shape="Status")`). A subscription waiting for approval, applying a change, or failed
/// is not in the state such a request requires.
///
/// Which statuses a change is admitted in is the rule
/// [`super::subscription_change_admission`] states for every mutator of a subscription, so
/// this names that rule's answer for a change to the resource set rather than a second
/// reading of it.
pub const RESOURCE_CHANGE_STATUS: Status = CHANGE_ADMITTING_STATUS;

/// A kind of resource a plan family requires every one of its subscriptions to cover
/// [`REQUIRED_KIND_MULTIPLICITY`] of.
///
/// The CloudFront family names two: "the associated resources must always include exactly
/// one Amazon CloudFront distribution and exactly one WAF web ACL". Which ARN names which
/// is read through [`super::resource_eligibility`]'s own classification, so this crate
/// places a resource ARN in exactly one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredKind {
    /// An Amazon CloudFront distribution.
    Distribution,
    /// A WAF web ACL.
    WebAcl,
}

/// The kind of required resource `resource_arn` names, or `None` for one that is not of a
/// required kind at all — a resource a subscription may also cover ("Amazon Route 53
/// hosted zones, and CloudFront KeyValueStores").
fn required_kind(resource_arn: &str) -> Option<RequiredKind> {
    if distribution_id(resource_arn).is_some() {
        return Some(RequiredKind::Distribution);
    }
    names_a_web_acl(resource_arn).then_some(RequiredKind::WebAcl)
}

/// The kinds of resource `plan_family` requires a subscription to cover exactly
/// [`REQUIRED_KIND_MULTIPLICITY`] of at all times.
///
/// Only the CloudFront family documents a composition; a family with no documented one
/// requires no particular kind, and a subscription of it is held only to the rule that it
/// covers at least one resource. Whether a request's `planFamily` names that family is the
/// crate's one reading of that question
/// ([`super::plan_catalog::is_cloudfront_plan_family`]).
fn required_kinds(plan_family: &str) -> &'static [RequiredKind] {
    if is_cloudfront_plan_family(plan_family) {
        &[RequiredKind::Distribution, RequiredKind::WebAcl]
    } else {
        &[]
    }
}

/// Whether `plan_family` requires every one of its subscriptions to cover a resource of
/// the kind `resource_arn` names.
///
/// Says what the resource IS, not whether this particular subscription may lose it: that
/// depends on what the subscription would be left covering, which is
/// [`plan_resource_removal`]'s question.
pub fn is_required_resource(plan_family: &str, resource_arn: &str) -> bool {
    required_kind(resource_arn)
        .is_some_and(|kind| required_kinds(plan_family).contains(&kind))
}

/// How many resources of each kind it requires a plan family's documented composition
/// admits: "the associated resources must always include exactly one Amazon CloudFront
/// distribution and exactly one WAF web ACL"
/// (`smithy_query(query="doc", shape="DisassociateResourcesFromSubscription")`), so the
/// multiplicity is exact — a set naming a second resource of a required kind satisfies the
/// composition no more than one naming none does.
const REQUIRED_KIND_MULTIPLICITY: usize = 1;

/// Whether `resource_arns` satisfies the composition `plan_family` documents: it names
/// exactly [`REQUIRED_KIND_MULTIPLICITY`] resource of every kind that family requires.
///
/// A family with no documented composition requires no kind at all, so every set satisfies
/// it; resources of no required kind are counted by no kind, so a set may name as many of
/// them as the modelled list holds.
fn satisfies_required_composition(plan_family: &str, resource_arns: &[String]) -> bool {
    required_kinds(plan_family).iter().all(|kind| {
        resource_arns
            .iter()
            .filter(|held| required_kind(held) == Some(*kind))
            .count()
            == REQUIRED_KIND_MULTIPLICITY
    })
}

/// The modelled refusal for a resource set that does not provide exactly one resource of
/// every kind `plan_family`'s documented composition requires, or `None` for a set that
/// provides them all.
///
/// The composition is a rule about the SET a subscription covers, so it is the same question
/// whether that set arrives whole in the request that MINTS the subscription or is the one a
/// change to a stored subscription would leave behind ([`plan_resource_removal`],
/// [`plan_resource_addition`]): all three ask [`satisfies_required_composition`], so a set
/// one admits is never a set another refuses — which is what keeps a stored subscription's
/// resources changeable, since a record minted over a set its own family's composition does
/// not admit could never be changed again.
///
/// It is refused in the same words either way: what failed is the resulting set against the
/// plan rather than any one resource, so the refusal is the one a resource set the plan does
/// not admit earns, built by the single constructor that owns that class
/// ([`super::resource_eligibility::resources_incompatible_with_plan_tier`]) — it names the
/// tier and no ARN, and `resourceId`, "the identifier of the resource that failed
/// validation", is unset for that same reason.
pub fn composition_refusal(
    plan_family: &str,
    plan_tier: &str,
    resource_arns: &[String],
) -> Option<ValidationException> {
    if satisfies_required_composition(plan_family, resource_arns) {
        return None;
    }
    Some(resources_incompatible_with_plan_tier(plan_tier))
}

/// Why a subscription's resource set could not be changed as a request asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceChangeRefusal {
    /// The subscription already has a change scheduled on it, so another one cannot be
    /// stacked on top — the conflict every mutator of this service reports.
    ChangePending,
    /// The subscription's status does not admit a change to its resources.
    Status(Status),
    /// The request named a resource the subscription already covers, so there is nothing
    /// of that name to add.
    AlreadyAssociated(String),
    /// The request named a resource ANOTHER subscription already covers, so this one cannot
    /// take it on.
    UsedByAnotherSubscription(String),
    /// The change would leave the subscription covering a resource set its PLAN does not
    /// admit — for the CloudFront family, one no longer holding the one distribution or the
    /// one web ACL its composition requires, or one holding a second of either. Carries the
    /// plan tier the subscription is on, which is what such a refusal states.
    IncompatibleWithPlanTier(String),
    /// The change would leave the subscription covering no resource at all.
    LeavesNoResources,
    /// The change would leave the subscription covering more resources than one
    /// subscription may hold: it covers `covered` and the request adds `adding`.
    TooManyResources { covered: usize, adding: usize },
}

/// The modelled error a [`ResourceChangeRefusal`] is answered with: the conflict for a
/// request the record's own pending state refuses, the business-rule failure for a request
/// whose resources or whose timing the rule refuses.
#[derive(Debug)]
pub enum ResourceChangeError {
    /// `ConflictException`, HTTP 409.
    Conflict(ConflictException),
    /// `ValidationException`, HTTP 400.
    Validation(ValidationException),
}

impl ResourceChangeError {
    /// This error as the error channel of the operation that asked: `conflict` and
    /// `validation` are that operation's own `ConflictException` and `ValidationException`
    /// constructors, and the one the arm names is handed back.
    ///
    /// Which class each arm is answered with is ONE rule, the same for every operation that
    /// changes a subscription's resource set, so it is stated here rather than once per
    /// handler: an operation names only its own two constructors, and an arm added to this
    /// enum, or a change of which class an arm answers with, is made in a single place
    /// instead of having to be repeated in each handler that could drift from it.
    pub fn into_operation_error<Error>(
        self,
        conflict: impl FnOnce(ConflictException) -> Error,
        validation: impl FnOnce(ValidationException) -> Error,
    ) -> Error {
        match self {
            Self::Conflict(exception) => conflict(exception),
            Self::Validation(exception) => validation(exception),
        }
    }
}

impl ResourceChangeRefusal {
    /// The modelled error for a request against the subscription `arn` names.
    ///
    /// `resourceId` is "the identifier of the resource that failed validation", which is
    /// the offending resource when exactly one of them failed and the subscription itself
    /// when the failure is about its own state or about its set as a whole.
    pub fn into_modelled(self, arn: &str) -> ResourceChangeError {
        match self {
            // The refusal the shared pending-change gate hands back
            // ([`super::pending_change_refusal`]), stated here because this enum is how the
            // two operations this module serves reach their own error channels.
            Self::ChangePending => {
                ResourceChangeError::Conflict(scheduled_change_pending(arn))
            }
            // Worded by the rule that decided it, so every mutator of a subscription
            // states a status that admits no change in the same sentence family.
            Self::Status(status) => ResourceChangeError::Validation(status_admission_refusal(
                SubscriptionChange::Resources,
                arn,
                status,
            )),
            Self::AlreadyAssociated(resource) => {
                ResourceChangeError::Validation(ValidationException {
                    message: format!(
                        "Cannot add {resource} to subscription {arn}: the resource is \
                         already associated with this subscription."
                    ),
                    resource_id: Some(resource),
                })
            }
            // The same rule `CreateSubscription` refuses a request under
            // ([`resource_already_subscribed`]), stated for the operation that would add
            // the resource to a subscription it is not on: the tail is the rule itself, so
            // it is worded as AWS words it there.
            Self::UsedByAnotherSubscription(resource) => {
                ResourceChangeError::Validation(ValidationException {
                    message: format!(
                        "Cannot add {resource} to subscription {arn}: resource must belong \
                         to your account and not be used in another subscription."
                    ),
                    resource_id: Some(resource),
                })
            }
            // The same refusal a resource set the plan tier does not cover earns, built by
            // the single constructor that owns that class
            // ([`super::resource_eligibility::resources_incompatible_with_plan_tier`]): what
            // failed is the resulting SET against the plan rather than any one resource, so
            // the message names the tier and no ARN, and `resourceId` — "the identifier of
            // the resource that failed validation" — is unset for that same reason.
            Self::IncompatibleWithPlanTier(plan_tier) => ResourceChangeError::Validation(
                resources_incompatible_with_plan_tier(&plan_tier),
            ),
            Self::LeavesNoResources => ResourceChangeError::Validation(ValidationException {
                message: format!(
                    "Cannot remove every resource from subscription {arn}: a subscription \
                     must always include at least one resource."
                ),
                resource_id: Some(arn.to_string()),
            }),
            Self::TooManyResources { covered, adding } => {
                ResourceChangeError::Validation(ValidationException {
                    message: format!(
                        "Cannot change the resources of subscription {arn}: it covers \
                         {covered} and the request adds {adding}; a subscription must \
                         include at most {MAX_SUBSCRIPTION_RESOURCES} resources."
                    ),
                    resource_id: Some(arn.to_string()),
                })
            }
        }
    }
}

/// Whether `record`'s own state admits a change to its resource set AT ALL, or why it does
/// not.
///
/// The question is about the stored subscription rather than about the change asked for, so
/// it is the same question in either direction: both [`plan_resource_removal`] and
/// [`plan_resource_addition`] ask it before they weigh the set a request would leave behind,
/// and this is the one place it is answered — the two operations cannot disagree about which
/// stored record admits a change, and a further admission condition is added here once.
///
/// "The subscription must be in an active state that is not pending other changes"
/// (`smithy_query(query="doc", shape="AssociateResourcesToSubscription")`): the status is
/// the first half of that sentence, the pending change the second.
fn state_admits_a_resource_change(
    record: &SubscriptionRecord,
) -> Result<(), ResourceChangeRefusal> {
    if !status_admits_change(SubscriptionChange::Resources, record.status) {
        return Err(ResourceChangeRefusal::Status(record.status));
    }
    // A subscription with a downgrade or a cancellation already scheduled is pending one —
    // asked through the one gate every mutator of a subscription asks
    // ([`super::pending_change_refusal`]), so this path and the handlers that answer their
    // own conflict variant cannot come to disagree about which records carry a change. The
    // arm is named rather than the refusal carried: the two operations this module serves
    // state every refusal through [`ResourceChangeRefusal::into_modelled`], whose
    // `ChangePending` arm is that same shared refusal.
    if pending_change_refusal(record, &record.arn).is_some() {
        return Err(ResourceChangeRefusal::ChangePending);
    }
    Ok(())
}

/// The resource set `record` is left with once the resources `requested` names are
/// removed, or why that removal is refused.
///
/// Decides nothing from the request's shape: the answer is about the set the change would
/// leave behind, so the same rule holds for one resource or for ten, named in any order,
/// and the caller writes the returned set back only on the success arm — a refused call
/// changes nothing.
///
/// A name the subscription does not cover takes nothing off the set, so it is no refusal of
/// its own: the set such a request leaves behind simply still holds everything it held. The
/// returned set is therefore EQUAL to the stored one for a request that removes nothing at
/// all, and a caller that writes only when the two differ writes nothing for it. What the
/// subscription covers is read as the RESOURCES its entries name
/// ([`super::resource_identity`]), so a request naming a covered resource in the other
/// separator takes that resource off.
pub fn plan_resource_removal(
    record: &SubscriptionRecord,
    requested: &[String],
) -> Result<Vec<String>, ResourceChangeRefusal> {
    state_admits_a_resource_change(record)?;
    // Keeping the stored order, and keeping every resource the request did not name —
    // including the ones it named that the subscription never covered, which are nothing
    // this set has to lose.
    let retained: Vec<String> = record
        .resource_arns
        .iter()
        .filter(|held| {
            !requested
                .iter()
                .any(|removed| names_the_same_resource(removed, held))
        })
        .cloned()
        .collect();
    // The composition is a rule about the SET the change leaves behind, so what decides
    // the request is whether that set still provides exactly one resource of each required
    // kind — not which kind each named resource happens to be. A set the plan does not
    // admit is refused as a statement about the plan, so the tier the subscription is on is
    // what it carries.
    if !satisfies_required_composition(&record.plan_family, &retained) {
        return Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
            record.plan_tier.clone(),
        ));
    }
    // A plan family with no documented composition is still held to the one rule every
    // subscription keeps: `resourceArns` is `@required` with `@length(min: 1)`.
    if retained.is_empty() {
        return Err(ResourceChangeRefusal::LeavesNoResources);
    }
    Ok(retained)
}

/// The resource set `record` is left with once the resources `requested` names are added,
/// or why that addition is refused.
///
/// The mirror of [`plan_resource_removal`], and the same shape of answer: what decides the
/// request is the set it would leave the subscription covering, so the rule holds for one
/// resource or for ten, named in any order, and the caller writes the returned set back
/// only on the success arm. A resource the subscription already covers is nothing this call
/// can add, exactly as one it does not cover is nothing a removal can take off; a resource
/// the request names twice names one resource. And because the answer is about that set, a
/// resource of a kind the subscription's plan family requires exactly one of is one the
/// subscription cannot take a second of, exactly as it is one it cannot be left without.
///
/// Whether a resource may join this subscription's PLAN is a different question, and one
/// that may need another service's answer: [`super::resource_eligibility`] owns it.
pub fn plan_resource_addition(
    record: &SubscriptionRecord,
    requested: &[String],
) -> Result<Vec<String>, ResourceChangeRefusal> {
    state_admits_a_resource_change(record)?;
    // In the order the request named them, so a caller reading the refusal sees its own
    // list's entries in its own order.
    for resource in requested {
        if record
            .resource_arns
            .iter()
            .any(|held| names_the_same_resource(held, resource))
        {
            return Err(ResourceChangeRefusal::AlreadyAssociated(resource.clone()));
        }
    }
    let mut covering = record.resource_arns.clone();
    for resource in requested {
        if !covering
            .iter()
            .any(|held| names_the_same_resource(held, resource))
        {
            covering.push(resource.clone());
        }
    }
    // The same composition question [`plan_resource_removal`] asks of the set a removal
    // leaves behind, asked of the set this addition would leave the subscription covering:
    // the multiplicity the family documents is exact, so a set that would hold a second
    // resource of a required kind is one the plan does not admit, refused as the statement
    // about the plan that it is.
    if !satisfies_required_composition(&record.plan_family, &covering) {
        return Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
            record.plan_tier.clone(),
        ));
    }
    // `resourceArns` is `@length(max: 10)` on the shape a subscription is REPORTED through,
    // so a set larger than that is not a subscription this service could answer with.
    if covering.len() > MAX_SUBSCRIPTION_RESOURCES {
        return Err(ResourceChangeRefusal::TooManyResources {
            covered: record.resource_arns.len(),
            adding: covering.len() - record.resource_arns.len(),
        });
    }
    Ok(covering)
}

/// A resource some stored subscription already covers, and the subscription covering it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoveredResource {
    /// The resource, as the request naming it spelled it.
    pub resource_arn: String,
    /// The ARN of the subscription that covers it.
    pub subscription_arn: String,
}

/// The first resource in `requested` that a subscription other than `subscription` already
/// covers, or `None` when no stored subscription covers any of them.
///
/// A resource is on at most ONE pricing plan: the business-rule failure this service models
/// is documented "the specified resource might already be associated with another
/// subscription" (`smithy_query(query="shape", shape="ValidationException")`), so a
/// subscription may be sold over a resource only while no other subscription covers it. A
/// stored subscription covers exactly the resources its own `resourceArns` names, whatever
/// status it is in and whatever change is pending on it — a subscription whose cancellation
/// has not taken effect yet is still the one covering them — so the question is answered
/// from the stored sets alone. Which resources those entries name is the crate's one reading
/// of that question ([`super::resource_identity`]), so a resource a stored set holds in one
/// separator is covered when a request names it in the other.
///
/// `subscription`, when given, is the subscription the request is ABOUT, which is never
/// "another" one: a request that names a resource its own subscription already covers is a
/// different refusal ([`ResourceChangeRefusal::AlreadyAssociated`]). WHICH subscription that
/// value names is the store's one reading of it ([`super::subscription_key`]) — the same
/// reading the record a change is applied to is found by — so the record it names is
/// excluded whichever separator the caller wrote its ARN with.
///
/// The answer is the FIRST resource the request named that is taken, in the request's own
/// order, so a caller reading the refusal sees its own list's first offending entry.
pub fn resource_in_another_subscription<'store>(
    stored: impl IntoIterator<Item = &'store SubscriptionRecord>,
    requested: &[String],
    subscription: Option<&str>,
) -> Option<CoveredResource> {
    let about = subscription.map(super::subscription_key);
    let mut found: Option<(usize, CoveredResource)> = None;
    for record in stored {
        let holder = super::subscription_key(&record.arn);
        if about.as_deref() == Some(&*holder) {
            continue;
        }
        for (position, resource) in requested.iter().enumerate() {
            let covered = record
                .resource_arns
                .iter()
                .any(|held| names_the_same_resource(held, resource));
            if covered && found.as_ref().is_none_or(|(at, _)| position < *at) {
                found = Some((
                    position,
                    CoveredResource {
                        resource_arn: resource.clone(),
                        subscription_arn: record.arn.clone(),
                    },
                ));
            }
        }
    }
    found.map(|(_position, covered)| covered)
}

/// How `CreateSubscription` states a resource another subscription already covers: the
/// modelled `ValidationException` (HTTP 400, "The request failed a business rule
/// validation").
///
/// The fixed text states the rule the request broke; the only variable part is the
/// offending resource ARN THE REQUEST named, so a caller can match it against the list it
/// sent. `resourceId` is "the identifier of the resource that failed validation", which is
/// that same resource. Recorded behaviour.
pub fn resource_already_subscribed(resource_arn: &str) -> ValidationException {
    ValidationException {
        message: format!(
            "Cannot create subscription with {resource_arn}: resource must belong to your \
             account and not be used in another subscription."
        ),
        resource_id: Some(resource_arn.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_types::DateTime;

    /// A stored subscription of `plan_family` covering `resources`, in `status`, with a
    /// change already scheduled on it when `scheduled`. Its plan tier is [`TIER`].
    fn record(
        plan_family: &str,
        resources: &[&str],
        status: Status,
        scheduled: bool,
    ) -> SubscriptionRecord {
        let now = DateTime::from_secs(1_800_000_000);
        SubscriptionRecord {
            arn: "arn:aws:pricingplanmanager::000000000000:subscription:sub_test".to_string(),
            plan_family: plan_family.to_string(),
            plan_tier: TIER.to_string(),
            usage_level: None,
            status,
            status_reason: None,
            resource_arns: resources.iter().map(|arn| (*arn).to_string()).collect(),
            scheduled_change: scheduled
                .then(|| super::super::ScheduledChangeRecord::pending_cancellation(now)),
            created_at: now,
            updated_at: now,
            client_token: None,
            approval_mode: super::super::ApprovalMode::Immediate,
            revision: super::super::FIRST_REVISION,
            sync_completes_at: None,
        }
    }

    /// The ARN forms each owning service mints, used as the rows below.
    const DISTRIBUTION: &str = "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE";
    const WEB_ACL: &str =
        "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/11111111-2222-3333-4444-555555555555";
    const HOSTED_ZONE: &str = "arn:aws:route53:::hostedzone/Z1EXAMPLE";
    const KEY_VALUE_STORE: &str = "arn:aws:cloudfront::000000000000:key-value-store/kvs-1";
    const SECOND_DISTRIBUTION: &str = "arn:aws:cloudfront::000000000000:distribution/E2EXAMPLE";
    const SECOND_WEB_ACL: &str =
        "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl2/66666666-7777-8888-9999-000000000000";

    /// The plan tier the subscriptions below are on, one of the published tiers "`FREE`,
    /// `PRO`, `BUSINESS`, or `PREMIUM`" (`smithy_query(query="doc", shape="Subscription",
    /// member="planTier")`). A refusal about the resulting set states the tier the
    /// subscription is on, so the rows that expect one expect this value.
    const TIER: &str = "FREE";

    /// Which resources a plan family requires a subscription to keep: for the CloudFront
    /// family its distribution and its web ACL, and nothing else anywhere.
    ///
    /// The family name is matched ignoring ASCII case, because `planFamily` is a plain
    /// string in the model rather than an enum.
    #[test]
    fn only_the_cloudfront_pair_is_required() {
        // (case, plan family, resource, required)
        let rows: [(&str, &str, &str, bool); 8] = [
            ("the distribution", "CloudFront", DISTRIBUTION, true),
            ("the web ACL", "CloudFront", WEB_ACL, true),
            ("a lower-cased family", "cloudfront", DISTRIBUTION, true),
            ("a hosted zone", "CloudFront", HOSTED_ZONE, false),
            ("a key value store", "CloudFront", KEY_VALUE_STORE, false),
            ("another family's distribution", "Route53", DISTRIBUTION, false),
            ("another family's web ACL", "Route53", WEB_ACL, false),
            ("another family's hosted zone", "Route53", HOSTED_ZONE, false),
        ];
        for (case, plan_family, resource, expected) in rows {
            let actual = is_required_resource(plan_family, resource);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected is_required_resource == {expected}, got {actual}"
            );
        }
    }

    /// RULE: a family that documents a composition admits only a set providing EXACTLY ONE
    /// resource of each kind it names — none and two are both refused — while a family the
    /// model documents no composition for admits any count.
    ///
    /// The rows walk the count of each required kind from zero past the required one, in
    /// either kind and in both at once, with and without the optional resources the same doc
    /// names around them.
    #[test]
    fn a_family_with_a_composition_admits_only_one_resource_of_each_required_kind() {
        // (case, plan family, the set, admitted)
        let rows: [(&str, &str, &[&str], bool); 12] = [
            ("no required kind at all", "CloudFront", &[HOSTED_ZONE], false),
            ("one of each", "CloudFront", &[DISTRIBUTION, WEB_ACL], true),
            (
                "one of each with the optional resources around them",
                "CloudFront",
                &[HOSTED_ZONE, DISTRIBUTION, KEY_VALUE_STORE, WEB_ACL],
                true,
            ),
            ("the distribution alone", "CloudFront", &[DISTRIBUTION], false),
            ("the web ACL alone", "CloudFront", &[WEB_ACL], false),
            (
                "two distributions and one web ACL",
                "CloudFront",
                &[DISTRIBUTION, SECOND_DISTRIBUTION, WEB_ACL],
                false,
            ),
            (
                "one distribution and two web ACLs",
                "CloudFront",
                &[DISTRIBUTION, WEB_ACL, SECOND_WEB_ACL],
                false,
            ),
            (
                "two of each",
                "CloudFront",
                &[DISTRIBUTION, SECOND_DISTRIBUTION, WEB_ACL, SECOND_WEB_ACL],
                false,
            ),
            (
                "two distributions behind an optional resource",
                "CloudFront",
                &[HOSTED_ZONE, DISTRIBUTION, SECOND_DISTRIBUTION, WEB_ACL],
                false,
            ),
            (
                "two distributions with no web ACL",
                "CloudFront",
                &[DISTRIBUTION, SECOND_DISTRIBUTION],
                false,
            ),
            (
                "two distributions of a family with no composition",
                "Route53",
                &[DISTRIBUTION, SECOND_DISTRIBUTION],
                true,
            ),
            (
                "one hosted zone of a family with no composition",
                "Route53",
                &[HOSTED_ZONE],
                true,
            ),
        ];
        for (case, plan_family, named, admitted) in rows {
            let resource_arns: Vec<String> =
                named.iter().map(|arn| (*arn).to_string()).collect();
            let refusal = composition_refusal(plan_family, TIER, &resource_arns);
            assert_eq!(
                refusal.is_none(),
                admitted,
                "case {case:?}: expected admitted == {admitted}, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    refusal.message,
                    resources_incompatible_with_plan_tier_message(TIER),
                    "case {case:?}: expected the plan-tier sentence, got {:?}",
                    refusal.message
                );
                assert_eq!(
                    refusal.resource_id, None,
                    "case {case:?}: a refusal about the set identifies no resource, got {:?}",
                    refusal.resource_id
                );
            }
        }
    }

    /// A removal is weighed against the set it leaves behind: the optional resources come
    /// off, the plan family's required ones do not, the set never empties, a resource the
    /// subscription does not cover takes nothing off the set and so leaves it as it stands,
    /// and a subscription that is not active, or that is already applying or pending a
    /// change of its own, refuses the change outright.
    #[test]
    fn a_removal_is_weighed_against_the_set_it_leaves_behind() {
        struct Case {
            label: &'static str,
            plan_family: &'static str,
            held: &'static [&'static str],
            status: Status,
            /// Whether the subscription already has a change scheduled on it.
            scheduled: bool,
            removed: &'static [&'static str],
            expected: Result<&'static [&'static str], ResourceChangeRefusal>,
        }

        let cases = [
            Case {
                label: "an optional resource of the CloudFront pair",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::Active,
                scheduled: false,
                removed: &[HOSTED_ZONE],
                expected: Ok(&[DISTRIBUTION, WEB_ACL]),
            },
            Case {
                label: "several optional resources at once",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE, KEY_VALUE_STORE],
                status: Status::Active,
                scheduled: false,
                removed: &[KEY_VALUE_STORE, HOSTED_ZONE],
                expected: Ok(&[DISTRIBUTION, WEB_ACL]),
            },
            Case {
                label: "the required distribution",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::Active,
                scheduled: false,
                removed: &[DISTRIBUTION],
                expected: Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
                    TIER.to_string(),
                )),
            },
            Case {
                label: "the required web ACL, named after an optional resource",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::Active,
                scheduled: false,
                removed: &[HOSTED_ZONE, WEB_ACL],
                expected: Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
                    TIER.to_string(),
                )),
            },
            Case {
                label: "both required resources at once",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::Active,
                scheduled: false,
                removed: &[DISTRIBUTION, WEB_ACL],
                expected: Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
                    TIER.to_string(),
                )),
            },
            Case {
                label: "a resource the subscription does not cover",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                removed: &[HOSTED_ZONE],
                expected: Ok(&[DISTRIBUTION, WEB_ACL]),
            },
            Case {
                label: "a resource of a required kind the subscription does not cover",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                removed: &[SECOND_DISTRIBUTION],
                expected: Ok(&[DISTRIBUTION, WEB_ACL]),
            },
            Case {
                label: "several resources the subscription does not cover",
                plan_family: "Route53",
                held: &[HOSTED_ZONE],
                status: Status::Active,
                scheduled: false,
                removed: &[KEY_VALUE_STORE, SECOND_DISTRIBUTION],
                expected: Ok(&[HOSTED_ZONE]),
            },
            Case {
                label: "a covered resource beside one the subscription does not cover",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::Active,
                scheduled: false,
                removed: &[HOSTED_ZONE, KEY_VALUE_STORE],
                expected: Ok(&[DISTRIBUTION, WEB_ACL]),
            },
            Case {
                label: "the only resource of a family with no required composition",
                plan_family: "Route53",
                held: &[HOSTED_ZONE],
                status: Status::Active,
                scheduled: false,
                removed: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::LeavesNoResources),
            },
            Case {
                label: "every resource of a family with no required composition",
                plan_family: "Route53",
                held: &[HOSTED_ZONE, KEY_VALUE_STORE],
                status: Status::Active,
                scheduled: false,
                removed: &[HOSTED_ZONE, KEY_VALUE_STORE],
                expected: Err(ResourceChangeRefusal::LeavesNoResources),
            },
            Case {
                label: "one of two resources of a family with no required composition",
                plan_family: "Route53",
                held: &[HOSTED_ZONE, KEY_VALUE_STORE],
                status: Status::Active,
                scheduled: false,
                removed: &[KEY_VALUE_STORE],
                expected: Ok(&[HOSTED_ZONE]),
            },
            Case {
                label: "a subscription waiting for approval",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::PendingApproval,
                scheduled: false,
                removed: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::Status(Status::PendingApproval)),
            },
            Case {
                label: "a subscription applying a change",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::SyncInProgress,
                scheduled: false,
                removed: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::Status(Status::SyncInProgress)),
            },
            Case {
                label: "a failed subscription",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::Failed,
                scheduled: false,
                removed: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::Status(Status::Failed)),
            },
            Case {
                label: "one of two distributions a CloudFront subscription holds",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, SECOND_DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                removed: &[DISTRIBUTION],
                expected: Ok(&[SECOND_DISTRIBUTION, WEB_ACL]),
            },
            Case {
                label: "both distributions a CloudFront subscription holds",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, SECOND_DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                removed: &[DISTRIBUTION, SECOND_DISTRIBUTION],
                expected: Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
                    TIER.to_string(),
                )),
            },
            Case {
                label: "a subscription with a change already scheduled",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL, HOSTED_ZONE],
                status: Status::Active,
                scheduled: true,
                removed: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::ChangePending),
            },
        ];

        for case in cases {
            let subject = record(case.plan_family, case.held, case.status, case.scheduled);
            let requested: Vec<String> =
                case.removed.iter().map(|arn| (*arn).to_string()).collect();
            let actual = plan_resource_removal(&subject, &requested);
            let expected = case
                .expected
                .map(|retained| retained.iter().map(|arn| (*arn).to_string()).collect());
            assert_eq!(
                actual, expected,
                "case {:?}: expected {expected:?}, got {actual:?}",
                case.label
            );
        }
    }

    /// RULE: a removal the resulting resource set does not admit is a statement about the
    /// PLAN — the modelled business-rule failure whose fixed sentence quotes the plan tier
    /// the subscription is on and names no resource, with no single resource identified.
    ///
    /// The rows differ along the tier the subscription is on, every published one plus one
    /// the docs do not publish, and along which required resource the removal would strip.
    #[test]
    fn a_removal_the_resulting_set_does_not_admit_states_the_plan_tier() {
        // Every published tier — "`FREE`, `PRO`, `BUSINESS`, or `PREMIUM`"
        // (`smithy_query(query="doc", shape="Subscription", member="planTier")`) — and one
        // outside that list, since `planTier` is a plain string in the model.
        for tier in ["FREE", "PRO", "BUSINESS", "PREMIUM", "ENTERPRISE"] {
            for removed in [DISTRIBUTION, WEB_ACL] {
                let case = format!("{tier} losing {removed}");
                let mut subject =
                    record("CloudFront", &[DISTRIBUTION, WEB_ACL], Status::Active, false);
                subject.plan_tier = tier.to_string();
                let refusal = plan_resource_removal(&subject, &[removed.to_string()])
                    .expect_err(&format!("case {case:?}: the removal must be refused"));
                let modelled = match refusal.into_modelled(&subject.arn) {
                    ResourceChangeError::Validation(validation) => validation,
                    other => panic!("case {case:?}: expected a validation failure, got {other:?}"),
                };
                let expected = format!(
                    "Resources are incompatible with plan tier '{tier}': modify resources \
                     or select a different tier."
                );
                assert_eq!(
                    modelled.message, expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    modelled.message
                );
                assert_eq!(
                    modelled.resource_id, None,
                    "case {case:?}: the refusal identifies no single resource, got {:?}",
                    modelled.resource_id
                );
            }
        }
    }

    /// An addition is weighed against the set it would leave the subscription covering:
    /// the named resources go on the end in request order, a repeat inside one request
    /// names one resource, a resource the subscription already covers is nothing to add,
    /// the set keeps exactly one resource of every kind its plan family requires, the set
    /// never grows past the modelled maximum, and a subscription that is not
    /// active, or that is pending a change of its own, refuses the change outright.
    #[test]
    fn an_addition_is_weighed_against_the_set_it_would_leave_covered() {
        struct Case {
            label: &'static str,
            plan_family: &'static str,
            held: &'static [&'static str],
            status: Status,
            /// Whether the subscription already has a change scheduled on it.
            scheduled: bool,
            added: &'static [&'static str],
            expected: Result<&'static [&'static str], ResourceChangeRefusal>,
        }

        /// A stored set of exactly [`MAX_SUBSCRIPTION_RESOURCES`] resources, and one of
        /// one short of it, so the rows below walk the modelled bound.
        const FULL: &[&str] = &[
            DISTRIBUTION,
            WEB_ACL,
            "arn:aws:route53:::hostedzone/Z1",
            "arn:aws:route53:::hostedzone/Z2",
            "arn:aws:route53:::hostedzone/Z3",
            "arn:aws:route53:::hostedzone/Z4",
            "arn:aws:route53:::hostedzone/Z5",
            "arn:aws:route53:::hostedzone/Z6",
            "arn:aws:route53:::hostedzone/Z7",
            "arn:aws:route53:::hostedzone/Z8",
        ];
        const ALMOST_FULL: &[&str] = &[
            DISTRIBUTION,
            WEB_ACL,
            "arn:aws:route53:::hostedzone/Z1",
            "arn:aws:route53:::hostedzone/Z2",
            "arn:aws:route53:::hostedzone/Z3",
            "arn:aws:route53:::hostedzone/Z4",
            "arn:aws:route53:::hostedzone/Z5",
            "arn:aws:route53:::hostedzone/Z6",
            "arn:aws:route53:::hostedzone/Z7",
        ];

        let cases = [
            Case {
                label: "one optional resource joins the CloudFront pair",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                added: &[HOSTED_ZONE],
                expected: Ok(&[DISTRIBUTION, WEB_ACL, HOSTED_ZONE]),
            },
            Case {
                label: "two resources at once, in the order the request names them",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                added: &[KEY_VALUE_STORE, HOSTED_ZONE],
                expected: Ok(&[DISTRIBUTION, WEB_ACL, KEY_VALUE_STORE, HOSTED_ZONE]),
            },
            Case {
                label: "a second distribution of a CloudFront subscription",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                added: &[SECOND_DISTRIBUTION],
                expected: Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
                    TIER.to_string(),
                )),
            },
            Case {
                label: "a second web ACL of a CloudFront subscription",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                added: &[SECOND_WEB_ACL],
                expected: Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
                    TIER.to_string(),
                )),
            },
            Case {
                label: "a second resource of a required kind behind an optional one",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                added: &[HOSTED_ZONE, SECOND_DISTRIBUTION],
                expected: Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
                    TIER.to_string(),
                )),
            },
            Case {
                label: "a second resource of each required kind at once",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                added: &[SECOND_DISTRIBUTION, SECOND_WEB_ACL],
                expected: Err(ResourceChangeRefusal::IncompatibleWithPlanTier(
                    TIER.to_string(),
                )),
            },
            Case {
                label: "a distribution joins a family with no documented composition",
                plan_family: "Route53",
                held: &[HOSTED_ZONE, DISTRIBUTION],
                status: Status::Active,
                scheduled: false,
                added: &[SECOND_DISTRIBUTION],
                expected: Ok(&[HOSTED_ZONE, DISTRIBUTION, SECOND_DISTRIBUTION]),
            },
            Case {
                label: "a resource named twice names one resource",
                plan_family: "Route53",
                held: &[HOSTED_ZONE],
                status: Status::Active,
                scheduled: false,
                added: &[KEY_VALUE_STORE, KEY_VALUE_STORE],
                expected: Ok(&[HOSTED_ZONE, KEY_VALUE_STORE]),
            },
            Case {
                label: "a resource the subscription already covers",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                added: &[WEB_ACL],
                expected: Err(ResourceChangeRefusal::AlreadyAssociated(
                    WEB_ACL.to_string(),
                )),
            },
            Case {
                label: "an already covered resource named behind a new one",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: false,
                added: &[HOSTED_ZONE, DISTRIBUTION],
                expected: Err(ResourceChangeRefusal::AlreadyAssociated(
                    DISTRIBUTION.to_string(),
                )),
            },
            Case {
                label: "the last resource the subscription has room for",
                plan_family: "CloudFront",
                held: ALMOST_FULL,
                status: Status::Active,
                scheduled: false,
                added: &[KEY_VALUE_STORE],
                expected: Ok(&[
                    DISTRIBUTION,
                    WEB_ACL,
                    "arn:aws:route53:::hostedzone/Z1",
                    "arn:aws:route53:::hostedzone/Z2",
                    "arn:aws:route53:::hostedzone/Z3",
                    "arn:aws:route53:::hostedzone/Z4",
                    "arn:aws:route53:::hostedzone/Z5",
                    "arn:aws:route53:::hostedzone/Z6",
                    "arn:aws:route53:::hostedzone/Z7",
                    KEY_VALUE_STORE,
                ]),
            },
            Case {
                label: "one resource past the modelled maximum",
                plan_family: "CloudFront",
                held: FULL,
                status: Status::Active,
                scheduled: false,
                added: &[KEY_VALUE_STORE],
                expected: Err(ResourceChangeRefusal::TooManyResources {
                    covered: MAX_SUBSCRIPTION_RESOURCES,
                    adding: 1,
                }),
            },
            Case {
                label: "two resources where there is room for one",
                plan_family: "CloudFront",
                held: ALMOST_FULL,
                status: Status::Active,
                scheduled: false,
                added: &[KEY_VALUE_STORE, HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::TooManyResources {
                    covered: MAX_SUBSCRIPTION_RESOURCES - 1,
                    adding: 2,
                }),
            },
            Case {
                label: "a subscription waiting for approval",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::PendingApproval,
                scheduled: false,
                added: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::Status(Status::PendingApproval)),
            },
            Case {
                label: "a subscription applying a change",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::SyncInProgress,
                scheduled: false,
                added: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::Status(Status::SyncInProgress)),
            },
            Case {
                label: "a failed subscription",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Failed,
                scheduled: false,
                added: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::Status(Status::Failed)),
            },
            Case {
                label: "a subscription with a change already scheduled",
                plan_family: "CloudFront",
                held: &[DISTRIBUTION, WEB_ACL],
                status: Status::Active,
                scheduled: true,
                added: &[HOSTED_ZONE],
                expected: Err(ResourceChangeRefusal::ChangePending),
            },
        ];

        for case in cases {
            let subject = record(case.plan_family, case.held, case.status, case.scheduled);
            let requested: Vec<String> = case.added.iter().map(|arn| (*arn).to_string()).collect();
            let actual = plan_resource_addition(&subject, &requested);
            let expected = case
                .expected
                .map(|covering| covering.iter().map(|arn| (*arn).to_string()).collect());
            assert_eq!(
                actual, expected,
                "case {:?}: expected {expected:?}, got {actual:?}",
                case.label
            );
        }
    }

    /// A stored subscription under `arn` covering `resources`.
    fn covering(arn: &str, resources: &[&str]) -> SubscriptionRecord {
        let mut stored = record("CloudFront", resources, Status::Active, false);
        stored.arn = arn.to_string();
        stored
    }

    /// RULE: a resource is covered by at most one subscription, so the resources a request
    /// names are weighed against every stored subscription's own set — whatever status it
    /// is in — and the first resource the request named that is taken is the answer.
    ///
    /// The rows differ along which stored subscription holds the resource, the kind of
    /// resource, where in the request's list it sits, how many are taken, and whether the
    /// subscription holding it is the one the request is about.
    #[test]
    fn a_resource_is_covered_by_at_most_one_subscription() {
        const FIRST: &str = "arn:aws:pricingplanmanager::000000000000:subscription/sub_first";
        const SECOND: &str = "arn:aws:pricingplanmanager::000000000000:subscription/sub_second";
        let mut pending = covering(SECOND, &[HOSTED_ZONE]);
        pending.status = Status::PendingApproval;
        let stored = vec![covering(FIRST, &[DISTRIBUTION, WEB_ACL]), pending];

        // (case, the resources the request names, the subscription it is about, the
        //  resource and the holder it is refused for)
        type Row<'a> = (
            &'a str,
            &'a [&'a str],
            Option<&'a str>,
            Option<(&'a str, &'a str)>,
        );
        let rows: &[Row<'_>] = &[
            (
                "a resource no subscription covers",
                &[SECOND_DISTRIBUTION, KEY_VALUE_STORE],
                None,
                None,
            ),
            (
                "the distribution an active subscription covers",
                &[DISTRIBUTION, SECOND_DISTRIBUTION],
                None,
                Some((DISTRIBUTION, FIRST)),
            ),
            (
                "a web ACL an active subscription covers",
                &[SECOND_DISTRIBUTION, WEB_ACL],
                None,
                Some((WEB_ACL, FIRST)),
            ),
            (
                "a resource a subscription waiting for approval covers",
                &[HOSTED_ZONE],
                None,
                Some((HOSTED_ZONE, SECOND)),
            ),
            (
                "two taken resources: the first the request named answers",
                &[WEB_ACL, HOSTED_ZONE],
                None,
                Some((WEB_ACL, FIRST)),
            ),
            (
                "the holder is the subscription the request is about",
                &[DISTRIBUTION, WEB_ACL],
                Some(FIRST),
                None,
            ),
            (
                "another subscription still holds it",
                &[DISTRIBUTION, HOSTED_ZONE],
                Some(FIRST),
                Some((HOSTED_ZONE, SECOND)),
            ),
            ("no resources at all", &[], None, None),
        ];

        for (case, requested, subscription, expected) in rows {
            let requested: Vec<String> =
                requested.iter().map(|arn| (*arn).to_string()).collect();
            let actual = resource_in_another_subscription(&stored, &requested, *subscription);
            let expected = expected.map(|(resource, holder)| CoveredResource {
                resource_arn: resource.to_string(),
                subscription_arn: holder.to_string(),
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: WHICH subscription a request is about is read the way this store reads any
    /// subscription ARN ([`super::super::subscription_key`]), so the record that request
    /// addresses is never scanned as a competing holder — whichever separator either side
    /// writes between the resource type and the subscription id — while every other stored
    /// subscription still answers for the resources it holds.
    ///
    /// The rows differ along the separator the subject record is stored under, the separator
    /// the request addresses it with, which stored subscription holds the named resource,
    /// the kind of resource, where in the request's list it sits, and whether the request
    /// names a subscription at all or one this store holds nothing under.
    #[test]
    fn the_subscription_a_request_is_about_is_excluded_under_either_spelling() {
        const SUBJECT_COLON: &str =
            "arn:aws:pricingplanmanager::000000000000:subscription:sub_subject";
        const SUBJECT_SLASH: &str =
            "arn:aws:pricingplanmanager::000000000000:subscription/sub_subject";
        const OTHER_COLON: &str = "arn:aws:pricingplanmanager::000000000000:subscription:sub_other";
        const OTHER_SLASH: &str = "arn:aws:pricingplanmanager::000000000000:subscription/sub_other";
        const ABSENT: &str = "arn:aws:pricingplanmanager::000000000000:subscription/sub_absent";

        // (case, the ARN the subject is stored under, the ARN the other holder is stored
        //  under, the subscription the request addresses, the resources it names, the
        //  resource and the holder it is refused for)
        type Row<'a> = (
            &'a str,
            &'a str,
            &'a str,
            Option<&'a str>,
            &'a [&'a str],
            Option<(&'a str, &'a str)>,
        );
        let rows: &[Row<'_>] = &[
            (
                "the subject addressed in the spelling it is stored under",
                SUBJECT_COLON,
                OTHER_COLON,
                Some(SUBJECT_COLON),
                &[DISTRIBUTION, WEB_ACL],
                None,
            ),
            (
                "the subject addressed with the other separator",
                SUBJECT_COLON,
                OTHER_COLON,
                Some(SUBJECT_SLASH),
                &[DISTRIBUTION, WEB_ACL],
                None,
            ),
            (
                "a subject stored under the slash, addressed with the colon",
                SUBJECT_SLASH,
                OTHER_COLON,
                Some(SUBJECT_COLON),
                &[WEB_ACL],
                None,
            ),
            (
                "a subject stored under the slash, addressed with the slash",
                SUBJECT_SLASH,
                OTHER_SLASH,
                Some(SUBJECT_SLASH),
                &[DISTRIBUTION],
                None,
            ),
            (
                "the other holder still answers for its own resource",
                SUBJECT_COLON,
                OTHER_SLASH,
                Some(SUBJECT_SLASH),
                &[HOSTED_ZONE],
                Some((HOSTED_ZONE, OTHER_SLASH)),
            ),
            (
                "the subject's resources are skipped, the taken one further down answers",
                SUBJECT_SLASH,
                OTHER_COLON,
                Some(SUBJECT_COLON),
                &[WEB_ACL, HOSTED_ZONE],
                Some((HOSTED_ZONE, OTHER_COLON)),
            ),
            (
                "the other holder addressed with the other separator: the subject answers",
                SUBJECT_COLON,
                OTHER_SLASH,
                Some(OTHER_COLON),
                &[DISTRIBUTION, HOSTED_ZONE],
                Some((DISTRIBUTION, SUBJECT_COLON)),
            ),
            (
                "a request about no subscription at all",
                SUBJECT_SLASH,
                OTHER_COLON,
                None,
                &[WEB_ACL],
                Some((WEB_ACL, SUBJECT_SLASH)),
            ),
            (
                "a subscription this store holds nothing under excludes nothing",
                SUBJECT_COLON,
                OTHER_COLON,
                Some(ABSENT),
                &[KEY_VALUE_STORE, DISTRIBUTION],
                Some((DISTRIBUTION, SUBJECT_COLON)),
            ),
            (
                "a resource no stored subscription covers",
                SUBJECT_COLON,
                OTHER_SLASH,
                Some(SUBJECT_SLASH),
                &[SECOND_DISTRIBUTION, KEY_VALUE_STORE],
                None,
            ),
        ];

        for (case, subject_arn, other_arn, subscription, requested, expected) in rows {
            let stored = vec![
                covering(subject_arn, &[DISTRIBUTION, WEB_ACL]),
                covering(other_arn, &[HOSTED_ZONE]),
            ];
            let requested: Vec<String> = requested.iter().map(|arn| (*arn).to_string()).collect();
            let actual = resource_in_another_subscription(&stored, &requested, *subscription);
            let expected = expected.map(|(resource, holder)| CoveredResource {
                resource_arn: resource.to_string(),
                subscription_arn: holder.to_string(),
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the refusal states the fixed text and the offending resource ARN the request
    /// named, and names that resource as the one that failed validation.
    #[test]
    fn the_refusal_names_the_resource_the_request_asked_for() {
        for resource in [DISTRIBUTION, WEB_ACL, HOSTED_ZONE] {
            let refusal = resource_already_subscribed(resource);
            assert_eq!(
                refusal.message,
                format!(
                    "Cannot create subscription with {resource}: resource must belong to \
                     your account and not be used in another subscription."
                ),
                "case {resource:?}: got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.resource_id.as_deref(),
                Some(resource),
                "case {resource:?}: got {:?}",
                refusal.resource_id
            );
        }
    }
}
