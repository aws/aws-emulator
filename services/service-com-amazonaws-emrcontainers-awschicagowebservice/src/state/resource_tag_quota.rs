// SPDX-License-Identifier: CC0-1.0

//! The per-resource USER-TAG QUOTA: the one sentence a request is refused with when the tag
//! set it would leave on a resource holds more tags than the quota admits, and the boundary
//! half of that refusal.
//!
//! THE RULE, which holds for every operation of this service that carries a resource's tag
//! set rather than for the one a report happened to cite: a tag set over the per-resource
//! user-tag quota is a TAG-QUOTA refusal, stated as the fixed sentence AWS words a tag-set
//! overflow with ([`resultant_tag_set_message`]) — not as the generic member-constraint
//! clause the request's tag map would otherwise earn from its own `@length` ceiling. The
//! sentence names the QUOTA and nothing else: neither the member the tags arrived at, nor
//! the resource, nor the pairs the request carried, nor how far over the quota the resultant
//! set would have gone, because what is reported is that the set RESULTING from the call
//! would be over the quota — the same fact however the call would have got there.
//!
//! The overflow reaches that rule from two directions, and one sentence answers both:
//!
//! * the tag set a request carries is itself over the quota, which the framework's own walk
//!   over the input schema finds as the tag map's `@length` ceiling before any handler runs
//!   ([`tag_quota_refusal`], reached from this service's one refusal-wording seam);
//! * the MERGE a `TagResource` asks for would leave the resource over it, which only the
//!   handler can know, because the resultant set is the stored tags plus the request's
//!   (`crate::ops::tag_resource`).
//!
//! Which MEMBER carries a resource's tag set is the model's answer: the top-level `tags`
//! map of the operations that create, start or tag a resource
//! (`smithy_query(query="digest")` — `CreateVirtualCluster`, `CreateManagedEndpoint`,
//! `CreateJobTemplate`, `CreateSecurityConfiguration`, `StartJobRun` and `TagResource` all
//! declare it, each targeting `TagMap`, `@length` 0..50). A map the request carries for
//! something OTHER than the resource's own tag set — `jobTemplateParameters`,
//! `parameterConfiguration`, or the `jobTags` a job template holds for the job runs started
//! from it later — is no resultant tag set of the call that carries it, so its own `@length`
//! ceiling keeps the generic collection clause.

use ::smithy_server_runtime::{Refusal, Refused, ViolationKind};

use super::MAX_RESOURCE_TAGS;

/// The modelled client-error shape a value-class refusal of this service travels under.
///
/// Every operation that carries a tag set declares it
/// (`smithy_query(query="operation",operation="StartJobRun,TagResource")`: `InternalServerException`,
/// `ResourceNotFoundException`, `ValidationException`), and it is the shape the framework's
/// own renderer names for a constraint refusal, so a tag-quota overflow keeps the class a
/// client already branches on for a bad request.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The input member a request carries the tag set of the resource it acts on at.
///
/// One spelling for every operation that has one: the model declares the member as a
/// top-level `tags` map on all six of them, so this is also the whole dotted path a boundary
/// violation about the map ITSELF reports — an offending entry of the map reports a longer
/// path (`tags.<key>`, `tags.<key>.member`) and is a refusal about that entry's value rather
/// than about the size of the set.
pub const RESOURCE_TAG_SET_MEMBER: &str = "tags";

/// The `message` a request whose resultant tag set would hold more than
/// [`MAX_RESOURCE_TAGS`] user tags is refused with, beside HTTP 400 and the modelled
/// `ValidationException` a client branches on.
///
/// Fixed text apart from the QUOTA it names, which is the limit the request would have
/// exceeded and the only number a client can act on.
#[must_use]
pub fn resultant_tag_set_message() -> String {
    format!("The resultant tag set must not have more than {MAX_RESOURCE_TAGS} user tags.")
}

/// How this service words a refusal the framework raised before any handler ran, for the one
/// class this module owns: a request whose own tag set is already over the quota.
///
/// The framework's walk finds that as the tag map's `@length` ceiling and would report it as
/// a generic member-constraint violation naming the member, the bound and the size of the
/// map. A tag set over the quota is refused as a tag-quota overflow instead, so one overflow
/// reads the same way whether the request carried it outright or a merge would have produced
/// it — and the whole refusal is that sentence, because the quota is weighed over the
/// request's tag set as a whole rather than stated as one clause among a request's other
/// member constraints.
///
/// `None` for every other refusal, which keeps the framework's wording and this service's
/// own ([`crate::service`]): a tag KEY or VALUE outside its own constraint, and a map the
/// call carries for anything other than the resource's tag set, are member constraints and
/// stay member constraints.
#[must_use]
pub fn tag_quota_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    violations
        .iter()
        .any(|violation| {
            violation.path == RESOURCE_TAG_SET_MEMBER && over_the_tag_quota(&violation.kind)
        })
        .then(|| Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: resultant_tag_set_message(),
        })
}

/// Whether `kind` is the tag map's own size ceiling — the quota this module states — rather
/// than some other constraint reported at that member.
///
/// The ceiling has to BE the quota: the sentence names the quota, so a `@length` maximum
/// that was not it would be reported with a number the request did not break.
fn over_the_tag_quota(kind: &ViolationKind) -> bool {
    match kind {
        ViolationKind::MaxLength(max) => {
            usize::try_from(*max).is_ok_and(|max| max == MAX_RESOURCE_TAGS)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::smithy_server_runtime::Violation;

    /// One violation of `kind` at `path`, as the framework's validating walk reports one.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: None,
            sensitive: false,
        }
    }

    /// RULE: the quota refusal answers a refusal that carries the tag map's OWN size ceiling,
    /// and nothing else — whatever else the same request broke.
    ///
    /// The rows span the boundary of the rule: the ceiling itself, the ceiling beside another
    /// member's violation, a constraint broken by one of the map's own ENTRIES (key and
    /// value), another map's own ceiling, the tag map reached at a member that is not the
    /// resource's tag set, and a refusal that is not a constraint refusal at all.
    #[test]
    fn only_the_resource_tag_sets_own_ceiling_is_a_quota_refusal() {
        let quota = i64::try_from(MAX_RESOURCE_TAGS).expect("the quota fits a length bound");
        let rows: Vec<(&str, Refusal, bool)> = vec![
            (
                "the tag map's own ceiling",
                Refusal::Invalid(vec![violation("tags", ViolationKind::MaxLength(quota))]),
                true,
            ),
            (
                "the ceiling beside another member's refusal",
                Refusal::Invalid(vec![
                    violation("name", ViolationKind::Pattern("^a+$".to_string())),
                    violation("tags", ViolationKind::MaxLength(quota)),
                ]),
                true,
            ),
            (
                "a tag key past its own length ceiling",
                Refusal::Invalid(vec![violation(
                    "tags.a-very-long-key.member",
                    ViolationKind::MaxLength(128),
                )]),
                false,
            ),
            (
                "a tag value outside its own pattern",
                Refusal::Invalid(vec![violation(
                    "tags.owner",
                    ViolationKind::Pattern(r"\S".to_string()),
                )]),
                false,
            ),
            (
                "another map's own ceiling",
                Refusal::Invalid(vec![violation(
                    "jobTemplateParameters",
                    ViolationKind::MaxLength(100),
                )]),
                false,
            ),
            (
                "a tag map that is not the resource's tag set",
                Refusal::Invalid(vec![violation(
                    "jobTemplateData.jobTags",
                    ViolationKind::MaxLength(quota),
                )]),
                false,
            ),
            (
                "the tag map below its length floor",
                Refusal::Invalid(vec![violation("tags", ViolationKind::MinLength(0))]),
                false,
            ),
            ("a refusal of the caller", Refusal::Unauthenticated, false),
        ];

        for (case, refusal, states_the_quota) in rows {
            let stated = tag_quota_refusal(&refusal);
            assert_eq!(
                stated.is_some(),
                states_the_quota,
                "case {case:?}: expected the quota refusal to be stated: {states_the_quota}, \
                 got {stated:?}"
            );
            if let Some(stated) = stated {
                assert_eq!(
                    stated.message,
                    format!(
                        "The resultant tag set must not have more than {MAX_RESOURCE_TAGS} \
                         user tags."
                    ),
                    "case {case:?}: expected the tag-quota sentence"
                );
                assert_eq!(
                    stated.code, VALIDATION_EXCEPTION,
                    "case {case:?}: expected the modelled client-error shape"
                );
            }
        }
    }
}
