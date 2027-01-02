// SPDX-License-Identifier: CC0-1.0

//! Resource tagging: the tags a resource of this service carries, and the ARN a
//! tagging operation names it by.
//!
//! A tagging operation addresses its resource by ARN rather than by id, so the
//! parse of that ARN, the tag map it resolves to and the one quota every resource's
//! tags are bounded by live here together — once — and the operations that add,
//! remove and report tags cannot disagree about any of them.
//!
//! Which ARNs it admits is a property of this SERVICE's resources rather than of the
//! `@pattern` the model puts on `GuardDutyArn`: that expression spells out only the
//! detector resource path and is older than the classes GuardDuty has since given a
//! `TagMap` and an ARN of their own (the Malware Protection plan, a custom detection
//! rule's association), which the endpoint takes as well. So the member carries
//! `skip_validation` in `crate::ops::types` and the ARN is resolved here, against the
//! records this service holds.

use super::*;

/// The `Tags` member a read of a taggable resource reports, from the tag map the
/// resource's record holds.
///
/// Every `Get`/`Describe` in this service projects its resource's tags through
/// here, so one rule answers all of them: the member is ALWAYS reported, and a
/// resource nothing tagged reports an EMPTY map rather than no member at all —
/// which is what GuardDuty answers for an untagged resource (the recorded
/// `GetDetector` response of a detector created without tags carries an empty
/// `tags` map). A client can therefore read the map on any resource of this
/// service without a null guard.
///
/// The `len 1..200` the model puts on `TagMap`
/// (`smithy_query(query="shape", shape="TagMap")`) bounds what a REQUEST may
/// carry — which is why a create or `TagResource` sending an empty map is
/// refused at the modelled boundary — and is not a floor on what a read of a
/// resource reports.
pub fn reported_tags(tags: &BTreeMap<String, String>) -> Option<HashMap<String, String>> {
    Some(
        tags.iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// A detector sub-resource that carries tags of its own.
///
/// One variant per collection hanging off [`Detector`] whose record has a tag
/// map; the detector itself is the ARN that carries no sub-resource path at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaggedSubResource {
    Filter,
    IpSet,
    ThreatIntelSet,
    TrustedEntitySet,
    ThreatEntitySet,
    PublishingDestination,
}

/// The ARN resource-path segment that names each sub-resource, which is the
/// segment that resource's own REST URI uses: `GetFilter` is bound to
/// `/detector/{DetectorId}/filter/{FilterName}`, `GetIPSet` to
/// `.../ipset/{IpSetId}`, `GetThreatIntelSet` to
/// `.../threatintelset/{ThreatIntelSetId}`, `GetTrustedEntitySet` to
/// `.../trustedentityset/{TrustedEntitySetId}`, `GetThreatEntitySet` to
/// `.../threatentityset/{ThreatEntitySetId}` and
/// `DescribePublishingDestination` to
/// `.../publishingDestination/{DestinationId}`
/// (`smithy_query(operation="GetFilter,GetIPSet,GetThreatIntelSet,GetTrustedEntitySet,GetThreatEntitySet,DescribePublishingDestination")`).
pub const TAGGED_SUB_RESOURCE_SEGMENTS: [(&str, TaggedSubResource); 6] = [
    ("filter", TaggedSubResource::Filter),
    ("ipset", TaggedSubResource::IpSet),
    ("threatintelset", TaggedSubResource::ThreatIntelSet),
    ("trustedentityset", TaggedSubResource::TrustedEntitySet),
    ("threatentityset", TaggedSubResource::ThreatEntitySet),
    (
        "publishingDestination",
        TaggedSubResource::PublishingDestination,
    ),
];

/// Which resource of this service a tagging ARN names, as its resource PATH
/// spells it out.
///
/// A taggable resource of GuardDuty either hangs off a detector — the detector
/// itself and every collection under it — or off the service's own records, which is
/// where a Malware Protection plan
/// ([`ComAmazonawsGuarddutyGuarddutyapiserviceState::malware_protection_plan_in`])
/// and a custom detection rule's association
/// ([`ComAmazonawsGuarddutyGuarddutyapiserviceState::detection_rule_association_by_id`])
/// live, so each is resolved in the map that holds it and they are kept apart here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaggedResourceKind {
    /// The `DetectorId` the resource path names, and the sub-resource the path
    /// continues into with the id that names it within the detector — `None` when
    /// the ARN names the detector itself.
    Detector {
        detector_id: String,
        sub_resource: Option<(TaggedSubResource, String)>,
    },
    /// One Malware Protection plan, named by the `MalwareProtectionPlanId` its
    /// create minted ([`malware_protection_plan_arn`] builds exactly this path).
    MalwareProtectionPlan { plan_id: String },
    /// One account's association with a custom detection rule, named by the rule it
    /// binds and the `AssociationId` its create minted
    /// ([`custom_detection_rule_association_arn`] builds exactly this path).
    CustomDetectionRuleAssociation {
        rule_id: String,
        association_id: String,
    },
}

/// The resource a tagging operation's `ResourceArn` names, as the ARN spells it
/// out: the scope it claims plus which resource of this service its resource path
/// addresses.
///
/// Form only. Nothing here is resolved against the store, and the claimed scope
/// is not checked either: the scope is [`scoped_tagged_resource`]'s job and the
/// records are the job of the resolution both halves of the tagging surface share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedResource {
    /// The partition the ARN claims.
    pub partition: String,
    /// The Region the ARN claims.
    pub region: String,
    /// The account the ARN claims.
    pub account_id: String,
    /// Which resource of this service the ARN's resource path names.
    pub resource: TaggedResourceKind,
}

/// The resource `arn` names, when `arn` is the ARN of a GuardDuty resource that
/// carries tags.
///
/// `None` when it is not: a resource path of no class this service keeps a tag map
/// for, or a detector path whose type segment is none of
/// [`TAGGED_SUB_RESOURCE_SEGMENTS`] — the PUBLISHED rule's own ARN
/// ([`custom_detection_rule_arn`]) is of that kind, because a published rule is
/// AWS-managed and carries no tag map of this account's.
///
/// The `@pattern` the model puts on `GuardDutyArn`
/// (`smithy_query(operation="ListTagsForResource")`) spells out only the DETECTOR
/// resource path, and is older than the resource classes GuardDuty has gained a
/// `TagMap` of their own since; the endpoint takes the ARN of any taggable
/// resource of the service, so the form admitted here is the set of ARNs this
/// service's own builders mint for a resource that carries tags rather than that
/// one expression (which is why the member carries `skip_validation` in
/// `crate::ops::types`).
pub fn parse_tagged_resource_arn(arn: &str) -> Option<TaggedResource> {
    let [_, partition, service, region, account_id, resource] = arn_fields(arn)?;
    if service != GUARDDUTY_ARN_SERVICE {
        return None;
    }
    let segments: Vec<&str> = resource.split('/').collect();
    let resource = match segments.as_slice() {
        ["detector", detector_id] if !detector_id.is_empty() => TaggedResourceKind::Detector {
            detector_id: (*detector_id).to_string(),
            sub_resource: None,
        },
        ["detector", detector_id, kind, id] if !detector_id.is_empty() && !id.is_empty() => {
            let sub_resource = TAGGED_SUB_RESOURCE_SEGMENTS
                .iter()
                .find(|(segment, _)| segment == kind)
                .map(|(_, sub_resource)| *sub_resource)?;
            TaggedResourceKind::Detector {
                detector_id: (*detector_id).to_string(),
                sub_resource: Some((sub_resource, (*id).to_string())),
            }
        }
        [MALWARE_PROTECTION_PLAN_ARN_SEGMENT, plan_id] if !plan_id.is_empty() => {
            TaggedResourceKind::MalwareProtectionPlan {
                plan_id: (*plan_id).to_string(),
            }
        }
        rest => rule_association_path(rest)?,
    };
    Some(TaggedResource {
        partition: partition.to_string(),
        region: region.to_string(),
        account_id: account_id.to_string(),
        resource,
    })
}

/// The custom-detection-rule association `segments` names, or `None` for a resource
/// path that is not one.
///
/// The association's path EXTENDS the rule's own
/// ([`custom_detection_rule_association_arn`]): the segments of
/// [`CUSTOM_DETECTION_RULE_ARN_PATH`], the rule's id, the association segment and the
/// association's id. The opening segments are taken from that constant rather than
/// spelled out again, so the path this resolves and the path a read reports cannot
/// drift apart.
fn rule_association_path(segments: &[&str]) -> Option<TaggedResourceKind> {
    let rule_path: Vec<&str> = CUSTOM_DETECTION_RULE_ARN_PATH.split('/').collect();
    let [rule_id, association, association_id] = segments.strip_prefix(rule_path.as_slice())?
    else {
        return None;
    };
    (*association == CUSTOM_DETECTION_RULE_ASSOCIATION_ARN_SEGMENT
        && !rule_id.is_empty()
        && !association_id.is_empty())
    .then(|| TaggedResourceKind::CustomDetectionRuleAssociation {
        rule_id: (*rule_id).to_string(),
        association_id: (*association_id).to_string(),
    })
}

/// The most tags one resource carries — the PUBLISHED quota, not a figure this
/// emulator chose: "Tagging is currently supported for detectors, finding filters,
/// IP sets, threat intel sets, and publishing destination, with a limit of 50 tags
/// per resource" (`smithy_query(query="doc", shape="ListTagsForResource")`).
///
/// It is a different quantity from the `len 1..200` on `TagMap`
/// (`smithy_query(shape="TagMap")`), which bounds how many pairs ONE REQUEST's map
/// may carry: a request inside that bound can still ask for more tags than a
/// resource may hold, and is refused here rather than at the modelled boundary.
/// The limit is stated for the resource and not for a path to it, so it holds
/// however the tags arrive — through `TagResource` or through the `Tags` member of
/// a create. The sentence predates the newer classes that carry a `TagMap` of
/// their own (the entity sets, the Malware Protection plan, the custom
/// detection-rule association), and the figure is applied to those too: one
/// ceiling for every resource of this service, which is also what the single
/// rejection message can say.
///
/// It also BOUNDS the store: a tag key is REQUEST-chosen, so without a ceiling a
/// caller adding fresh keys to one resource could grow its map without limit — the
/// hazard [`MAX_CLIENT_TOKENS`] guards for request-chosen token keys.
pub const TAGS_PER_RESOURCE: usize = 50;

/// The message a write that would leave a resource carrying more than
/// [`TAGS_PER_RESOURCE`] tags is refused with. Like every other rejection here it
/// names the limit and the resource it bounds, never the caller's keys — see
/// [`publishing_destination_limit_message`]. The resource is named as "the
/// resource" because the limit reaches every class of them and is the same for
/// each.
pub fn tag_limit_message() -> String {
    format!(
        "The request is rejected because the resource has reached the limit of {TAGS_PER_RESOURCE} tags."
    )
}

/// Refuse a write that would leave ONE resource carrying more than
/// [`TAGS_PER_RESOURCE`] tags, with [`tag_limit_message`]; `None` when it fits.
///
/// `carried` is the map the resource holds now and `requested` the keys the
/// request carries: a key the resource already carries is OVERWRITTEN rather than
/// appended, so it grows the resource by nothing. Decided before anything is
/// written, so a refused request persists none of the request's tags — not even
/// the ones that would have fitted.
pub fn tag_count_rejection<'keys>(
    carried: &BTreeMap<String, String>,
    requested: impl IntoIterator<Item = &'keys str>,
) -> Option<String> {
    let added = requested
        .into_iter()
        .filter(|key| !carried.contains_key(*key))
        .count();
    (carried.len() + added > TAGS_PER_RESOURCE).then(tag_limit_message)
}

/// The same rule for a CREATE: the resource does not exist yet, so the whole
/// `TagMap` the request carries is what it would be created carrying. A create
/// that names no `Tags` member at all carries nothing and is never refused.
pub fn created_tag_count_rejection(tags: Option<&HashMap<String, String>>) -> Option<String> {
    tag_count_rejection(
        &BTreeMap::new(),
        tags.into_iter().flatten().map(|(key, _)| key.as_str()),
    )
}

/// The resource `arn` names, once the SCOPE it claims has been checked against the
/// endpoint serving `region`.
///
/// `None` unless the ARN could name a resource this endpoint serves: the partition
/// and account it claims must be this emulator's ([`::engine::emulator_arn`] mints
/// every ARN here under them) and the Region must be the one serving the request,
/// because every resource of this service that carries a tag map is regional — "you
/// must create a detector in each Region where you enable the service"
/// (`smithy_query(query="doc",shape="CreateDetector")`), and a Malware Protection
/// plan and a rule association are likewise made through one Region's endpoint and
/// reported by that one alone.
///
/// Form and scope only: nothing here is resolved against the store. Both halves of
/// the tagging surface reach the store through this one check, so neither can admit
/// an ARN the other turns away.
fn scoped_tagged_resource(region: &str, arn: &str) -> Option<TaggedResource> {
    let resource = parse_tagged_resource_arn(arn)?;
    (resource.partition == PARTITION
        && resource.region == region
        && resource.account_id == ::engine::emulator_account_id())
    .then_some(resource)
}

/// Whether a sub-resource whose delete has already been ACCEPTED still resolves —
/// the ONE way the two halves of the tagging surface differ, named here so it is the
/// only thing either half decides for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeletedSubResources {
    /// Resolved: such a record is RETAINED to be reported and its own `Get` still
    /// reports it, so REPORTING its tags is consistent.
    Resolved,
    /// Resolved by nothing: a record that is out of use takes no WRITE, so it is
    /// refused exactly like an id the detector never held.
    Unresolved,
}

impl DeletedSubResources {
    /// Whether a record resolves under this rule, given whether its delete has
    /// been accepted ([`IpSetRecord::is_deleting`],
    /// [`ThreatIntelSetRecord::is_deleting`]) — asked of every family whose own `Get`
    /// still reports such a record.
    fn resolves(self, is_deleting: bool) -> bool {
        matches!(self, Self::Resolved) || !is_deleting
    }
}

/// The whole `ResourceArn` -> tag-map resolution, written ONCE for both borrow
/// kinds: the scope check, the per-class lookup — the Malware Protection plan in the
/// service's own map, the detector in its — and the per-collection dispatch over
/// every sub-resource [`TAGGED_SUB_RESOURCE_SEGMENTS`] names.
///
/// [`ComAmazonawsGuarddutyGuarddutyapiserviceState::tagged_resource_tags`] and
/// [`ComAmazonawsGuarddutyGuarddutyapiserviceState::tagged_resource_tags_mut`]
/// differ only in the map lookup (`get` or `get_mut`), in the detector accessor they
/// borrow through and in whether a record whose delete has been accepted resolves
/// ([`DeletedSubResources`]), so the decision tree itself lives here: a seventh
/// taggable sub-resource is resolved once and both halves gain it together, which is
/// what makes "a report and a write cannot disagree about which ARN names which
/// resource" a property of the code rather than of two bodies kept in step by hand.
///
/// An ARN that names no taggable resource of this service early-returns `None` from
/// the enclosing function, which is why this expands only inside one returning
/// `Option`.
macro_rules! tagged_resource_tags_of {
    (
        $state:expr, $region:expr, $arn:expr,
        $detector_in:ident, $get:ident, $deleted:expr
        $(, $mutability:tt)?
    ) => {{
        let region: &str = $region;
        let deleted: DeletedSubResources = $deleted;
        let resource = scoped_tagged_resource(region, $arn)?;
        let (detector_id, sub_resource) = match &resource.resource {
            // A plan hangs off the service's own records rather than off a detector,
            // and is regional for the same reason one is
            // ([`ComAmazonawsGuarddutyGuarddutyapiserviceState::malware_protection_plan_in`]),
            // so it is resolved in the plan map under the Region serving the request.
            TaggedResourceKind::MalwareProtectionPlan { plan_id } => {
                return $state
                    .malware_protection_plans
                    .$get(plan_id)
                    .filter(|plan| plan.region == region)
                    .map(|plan| & $($mutability)? plan.tags);
            }
            // An association hangs off the service's own records too, keyed by the
            // Region serving the request and the rule it binds, with the id a handle
            // onto that rule's association — the resolution
            // [`ComAmazonawsGuarddutyGuarddutyapiserviceState::detection_rule_association_by_id`]
            // makes for the association's own read.
            TaggedResourceKind::CustomDetectionRuleAssociation {
                rule_id,
                association_id,
            } => {
                return $state
                    .custom_detection_rule_associations
                    .$get(&(region.to_string(), rule_id.clone()))
                    .filter(|record| record.association_id == *association_id)
                    .map(|record| & $($mutability)? record.tags);
            }
            TaggedResourceKind::Detector {
                detector_id,
                sub_resource,
            } => (detector_id, sub_resource),
        };
        let detector = $state.$detector_in(region, detector_id)?;
        let Some((sub_resource, id)) = sub_resource else {
            return Some(& $($mutability)? detector.tags);
        };
        match sub_resource {
            // A filter and a publishing destination carry no deleting status at all:
            // their delete REMOVES the record, so the id resolving at all is already
            // the whole liveness check.
            TaggedSubResource::Filter => detector
                .filters
                .$get(id)
                .map(|f| & $($mutability)? f.tags),
            TaggedSubResource::IpSet => detector
                .ip_sets
                .$get(id)
                .filter(|s| deleted.resolves(s.is_deleting()))
                .map(|s| & $($mutability)? s.tags),
            TaggedSubResource::ThreatIntelSet => detector
                .threat_intel_sets
                .$get(id)
                .filter(|s| deleted.resolves(s.is_deleting()))
                .map(|s| & $($mutability)? s.tags),
            // An ENTITY SET carries no deleting status either: its delete REMOVES the
            // record ([`delete_entity_set`]), so the id resolving at all is already the
            // whole liveness check, exactly as it is for a filter.
            TaggedSubResource::TrustedEntitySet => detector
                .trusted_entity_sets
                .$get(id)
                .map(|s| & $($mutability)? s.tags),
            TaggedSubResource::ThreatEntitySet => detector
                .threat_entity_sets
                .$get(id)
                .map(|s| & $($mutability)? s.tags),
            TaggedSubResource::PublishingDestination => detector
                .publishing_destinations
                .$get(id)
                .map(|d| & $($mutability)? d.tags),
        }
    }};
}

impl ComAmazonawsGuarddutyGuarddutyapiserviceState {
    /// The tag map of the resource `arn` names, as `region`'s endpoint holds it,
    /// for an operation that only REPORTS tags.
    ///
    /// Resolution is [`Self::tagged_resource_tags_mut`]'s — the same ARN form, the
    /// same scope check and the same records, because both expand the one
    /// resolution `tagged_resource_tags_of!` holds — except that this one keeps
    /// resolving a set whose delete has been accepted
    /// ([`DeletedSubResources::Resolved`]), because that record is RETAINED to be
    /// reported and its own `Get` still reports it, so reporting its tags is
    /// consistent while writing them is not. A family whose delete DROPS the record
    /// resolves to nothing here either way. This one borrows the store immutably,
    /// so reporting tags cannot move anything a later caller reads.
    pub fn tagged_resource_tags(
        &self,
        region: &str,
        arn: &str,
    ) -> Option<&BTreeMap<String, String>> {
        tagged_resource_tags_of!(
            self,
            region,
            arn,
            detector_in,
            get,
            DeletedSubResources::Resolved
        )
    }

    /// The tag map of the resource `arn` names, as `region`'s endpoint holds it,
    /// for an operation that WRITES tags.
    ///
    /// `None` unless the ARN names a resource this endpoint serves: the scope it
    /// claims must be the one [`scoped_tagged_resource`] admits, and the record must
    /// exist.
    ///
    /// Tags are kept on the resource's own record, so the map this hands back is
    /// the one its read reports: nothing can tag a resource in a place its
    /// `Get`/`Describe` does not look.
    ///
    /// A sub-resource whose delete has already been ACCEPTED resolves to `None`
    /// here ([`DeletedSubResources::Unresolved`]), so it is refused exactly like an
    /// id the detector never held. A record in that state is retained only to be
    /// REPORTED — it is named by no listing, occupies none of the detector's slots
    /// and no update may move it — so a write against it is a write against a
    /// resource that is out of use. The REPORTING seam
    /// ([`Self::tagged_resource_tags`]) keeps resolving it, because its own `Get`
    /// still reports it.
    pub fn tagged_resource_tags_mut(
        &mut self,
        region: &str,
        arn: &str,
    ) -> Option<&mut BTreeMap<String, String>> {
        tagged_resource_tags_of!(
            self,
            region,
            arn,
            detector_in_mut,
            get_mut,
            DeletedSubResources::Unresolved,
            mut
        )
    }
}
