// SPDX-License-Identifier: CC0-1.0

//! The one class of modelled requirement this service does NOT apply on the wire: the
//! MAXIMUM number of entries a condition list of a `CategoriesAttributeFilter` may carry.
//!
//! # The rule
//!
//! Every collection a request to this service can carry is one of the filter's condition
//! lists — `CategoriesAttributeFilter$OrConditions` (`CategoriesAttributeOrConditionList`)
//! and `CategoriesAttributeAndCondition$TagConditions` (`TagAndConditionList`), both declared
//! `@length(min: 0, max: 25)`
//! (`smithy_query(query="closure",operation="ListRealtimeContactAnalysisSegments")`) — and
//! that maximum is a documentation bound rather than a server-side check: recorded behaviour
//! shows a filter carrying more conditions than the maximum READ rather than refused, so the
//! request reaches the contact lookup and is answered by what the lookup finds. A refusal
//! stated for that bound would both refuse a request Contact Lens serves and, where the same
//! request breaks a requirement that IS applied, add a complaint to the finding list that
//! names no real violation.
//!
//! Nothing else about a condition list is relaxed. Its `@length` MINIMUM is still applied, and
//! so is every constraint its ELEMENTS declare (`TagCondition$TagKey`'s length, the
//! `TagComparisonType` value set) — those are checked AT the element, one step deeper than the
//! collection, and recorded behaviour shows them refused.
//!
//! What still bounds a filter: this service's OWN ceiling on how many condition entries one
//! request may carry into evaluation ([`MAX_EVALUATED_CONDITIONS`]), checked before such a
//! request is served — whether or not the model's own walk found anything to complain about,
//! since a filter breaking no modelled maximum can still carry far more entries than the
//! ceiling admits ([`clause_over_the_ceiling`]). Relaxing the modelled maximum MOVES the clamp
//! from the model's walk to
//! that ceiling rather than removing it — the shape
//! `services/service-com-amazonaws-appconfig-amazonappconfig/src/service/unenforced_treatments_bound.rs`
//! takes for its own relaxed bound. The cost a filter drives is the PRODUCT of the conditions
//! it carries, the rules the page's categories name and the page's own length, so a ceiling on
//! the first factor is what keeps that product bounded: the other two are the model's own
//! (`MaxResults` `@range(max: 100)`, `MatchedCategories` / `MatchedDetails`
//! `@length(max: 150)`) and come from stored state rather than from the request. The handler
//! evaluates the filter ONCE per distinct rule a page names rather than once per category
//! (`crate::ops::list_realtime_contact_analysis_segments`), which is what makes the second
//! factor the page's distinct rules.
//!
//! # Why a judgement in front of the walk
//!
//! The walk that refuses such a request is model-driven and runs inside the framework's own
//! deserialize -> validate -> handle -> serialize sequence, before any handler is reached, so
//! no handler can admit a list the walk rejects. The only layer that can is one in FRONT of
//! that sequence, which is [`super::front_door`] — and the two steps it needs there are the
//! tree's shared ones ([`::service_common::past_the_walk`]): this module answers only WHICH
//! requirement goes unapplied, and how large a filter this service evaluates at all.

use ::aws_smithy_schema_server::constraints::path;
use ::serde_json::{Map, Value};
use ::smithy_server_runtime::{Violation, ViolationKind};

/// The collection members a request to this operation can carry, as the model declares them;
/// a reported path spells each in lowerCamel ([`path::member`]).
///
/// Read off the operation's own input closure (see the module docs): these are every member
/// of it that targets a list or a map, and each declares the same `@length(min: 0, max: 25)`.
/// Every other bounded collection the model declares belongs to the OUTPUT, which no request
/// carries and no walk judges.
const CONDITION_LIST_MEMBERS: [&str; 2] = ["OrConditions", "TagConditions"];

/// Whether `violation` states the requirement this service does not apply: the MAXIMUM number
/// of entries one of the filter's condition lists carries.
///
/// Keyed on the member and the CLASS of violation alone — a length maximum broken by the
/// COLLECTION itself — so it holds at whatever depth that collection sits (a `TagConditions`
/// inside an `OrConditions` element as much as one under `AndCondition`) and for nothing else:
/// the list's own minimum keeps its refusal, and a violation one step deeper
/// (`…tagConditions.<position>.member.tagKey`) is a constraint of an ELEMENT, which this
/// service does apply.
#[must_use]
pub(super) fn is_unapplied(violation: &Violation) -> bool {
    matches!(violation.kind, ViolationKind::MaxLength(_))
        && CONDITION_LIST_MEMBERS
            .iter()
            .any(|member| names_the_collection(&violation.path, member))
}

/// Whether `reported` is the path of the collection member `member` itself — the member's own
/// segment at the END of the path, so a clause stated INSIDE that collection does not match.
fn names_the_collection(reported: &str, member: &str) -> bool {
    let segment = path::member(member);
    match reported.rsplit_once('.') {
        Some((_, last)) => last == segment,
        None => reported == segment,
    }
}

/// How many condition entries one request's filter may carry into evaluation — this service's
/// OWN resource ceiling, and not a requirement of the model.
///
/// A request past it is refused rather than served, so relaxing the modelled maximum moves the
/// clamp here instead of removing it. The figure is a CONSTANT of this service, read off the
/// model's own maxima rather than off any request (see the module docs for the product it
/// bounds): an order of magnitude above the largest filter recorded served, and far below a
/// list whose evaluation would be felt.
const MAX_EVALUATED_CONDITIONS: usize = 256;

/// The member the filter is carried on, spelled as the restJson1 body carries it
/// (`smithy_query(query="closure",operation="ListRealtimeContactAnalysisSegments")`).
const LIST_FILTER_MEMBER: &str = "ListFilter";
/// See [`LIST_FILTER_MEMBER`].
const CATEGORIES_FILTER_MEMBER: &str = "CategoriesAttributeFilter";
/// See [`LIST_FILTER_MEMBER`].
const OR_CONDITIONS_MEMBER: &str = "OrConditions";
/// See [`LIST_FILTER_MEMBER`].
const AND_CONDITION_MEMBER: &str = "AndCondition";
/// See [`LIST_FILTER_MEMBER`].
const TAG_CONDITIONS_MEMBER: &str = "TagConditions";
/// See [`LIST_FILTER_MEMBER`].
const TAG_CONDITION_MEMBER: &str = "TagCondition";

/// `violations` with every clause about an unapplied condition-list maximum restated over the
/// bound this service DOES apply — [`MAX_EVALUATED_CONDITIONS`] in place of the model's
/// maximum.
///
/// What a refusal states has to be the requirement that refused the request: past the ceiling
/// the modelled maximum is not what the request was measured against, so stating it would tell
/// a client a bound this service does not apply. The clause class, the member it is stated at
/// and the value echo stay the walk's own, so only the number changes.
#[must_use]
pub(super) fn stated_over_the_ceiling(violations: &[Violation]) -> Vec<Violation> {
    let ceiling = i64::try_from(MAX_EVALUATED_CONDITIONS).unwrap_or(i64::MAX);
    violations
        .iter()
        .map(|violation| {
            if is_unapplied(violation) {
                Violation {
                    kind: ViolationKind::MaxLength(ceiling),
                    ..violation.clone()
                }
            } else {
                violation.clone()
            }
        })
        .collect()
}

/// The clause a filter past [`MAX_EVALUATED_CONDITIONS`] is refused with where the walk found
/// nothing to restate, and `None` for a filter this service evaluates.
///
/// The ceiling is this service's OWN requirement, so it is broken by a filter the model's walk
/// is content with as much as by one it complains about: every condition list of the filter is
/// `@length(max: 25)` and the filter nests one list inside each element of another, so a filter
/// breaking no modelled maximum still carries far more entries than the ceiling admits. Such a
/// request has no clause of the walk's to restate ([`stated_over_the_ceiling`] restates what the
/// walk found, which is nothing), and refusing it is what makes relaxing the modelled maximum a
/// MOVE of the clamp rather than its removal.
///
/// The clause is stated at the member the request carries the filter on, because the count is
/// over the filter as a WHOLE rather than over one of its lists, and echoes the entries counted
/// the way the walk renders a collection it length-checked (`<n> items`), so a client reads one
/// wording whichever side of the walk answered.
#[must_use]
pub(super) fn clause_over_the_ceiling(members: Option<&Map<String, Value>>) -> Option<Violation> {
    let carried = carried_conditions(members);
    (carried > MAX_EVALUATED_CONDITIONS).then(|| Violation {
        path: path::member(LIST_FILTER_MEMBER),
        kind: ViolationKind::MaxLength(i64::try_from(MAX_EVALUATED_CONDITIONS).unwrap_or(i64::MAX)),
        value: Some(format!("{carried} items")),
        sensitive: false,
    })
}

/// Whether the filter the request carries is one this service evaluates at all: at most
/// [`MAX_EVALUATED_CONDITIONS`] condition entries, counted over every condition list of it.
///
/// Read from the request's body as it arrived ([`super::front_door::body_members`]), because
/// this is asked ahead of the walk that builds the operation's input. A body carrying no filter
/// carries no condition and is within the ceiling.
///
/// The complement of [`clause_over_the_ceiling`], which states the clause such a filter is
/// refused with: both read the one count, so the request a refusal is stated for is exactly the
/// request this answers `false` for.
#[must_use]
pub(super) fn within_the_evaluated_ceiling(members: Option<&Map<String, Value>>) -> bool {
    carried_conditions(members) <= MAX_EVALUATED_CONDITIONS
}

/// How many condition entries the request's filter carries: each `OrConditions` element and
/// each tag condition under it, an `AndCondition` with its tag conditions, and a `TagCondition`
/// named on its own.
///
/// Counting walks the already-parsed body, whose size the transport bounds, and allocates
/// nothing.
fn carried_conditions(members: Option<&Map<String, Value>>) -> usize {
    let Some(filter) = members
        .and_then(|members| members.get(LIST_FILTER_MEMBER))
        .and_then(|filter| filter.get(CATEGORIES_FILTER_MEMBER))
    else {
        return 0;
    };
    let tag_conditions = |condition: &Value| -> usize {
        condition
            .get(TAG_CONDITIONS_MEMBER)
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    };
    let or_conditions = filter
        .get(OR_CONDITIONS_MEMBER)
        .and_then(Value::as_array)
        .map_or(0, |conditions| {
            conditions.len() + conditions.iter().map(tag_conditions).sum::<usize>()
        });
    let and_condition = filter
        .get(AND_CONDITION_MEMBER)
        .map_or(0, |condition| 1 + tag_conditions(condition));
    let tag_condition = usize::from(filter.get(TAG_CONDITION_MEMBER).is_some());
    or_conditions + and_condition + tag_condition
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` of class `kind`, as the validating walk builds one: a clause
    /// about a collection carries the walk's own rendering of its element count.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("26 items".to_string()),
            sensitive: false,
        }
    }

    /// RULE: the only unapplied requirement is a condition list's own length MAXIMUM, at
    /// whatever depth that list sits.
    ///
    /// The rows span what the rule generalises over: which condition list is over its
    /// maximum, how deeply it is nested, the clause class (a maximum, a minimum, a range, a
    /// pattern), and whether the clause is about the collection or about something inside it.
    #[test]
    fn only_a_condition_lists_own_maximum_goes_unapplied() {
        // (case, the violation the walk reported, whether this service applies it)
        let rows: [(&str, Violation, bool); 9] = [
            (
                "the or-conditions list over its maximum",
                violation(
                    "listFilter.categoriesAttributeFilter.orConditions",
                    ViolationKind::MaxLength(25),
                ),
                true,
            ),
            (
                "an and-condition's tag conditions over their maximum",
                violation(
                    "listFilter.categoriesAttributeFilter.andCondition.tagConditions",
                    ViolationKind::MaxLength(25),
                ),
                true,
            ),
            (
                "the tag conditions of an or-condition element over their maximum",
                violation(
                    "listFilter.categoriesAttributeFilter.orConditions.1.member.tagConditions",
                    ViolationKind::MaxLength(25),
                ),
                true,
            ),
            (
                "the or-conditions list under a minimum",
                violation(
                    "listFilter.categoriesAttributeFilter.orConditions",
                    ViolationKind::MinLength(1),
                ),
                false,
            ),
            (
                "an element's tag key below its minimum length",
                violation(
                    "listFilter.categoriesAttributeFilter.orConditions.1.member.tagConditions.\
                     1.member.tagKey",
                    ViolationKind::MinLength(1),
                ),
                false,
            ),
            (
                "an element's tag key above its maximum length",
                violation(
                    "listFilter.categoriesAttributeFilter.tagCondition.tagKey",
                    ViolationKind::MaxLength(128),
                ),
                false,
            ),
            (
                "an element's comparison type outside its value set",
                violation(
                    "listFilter.categoriesAttributeFilter.tagCondition.comparisonType",
                    ViolationKind::EnumValue(vec!["EQUALS".to_string()]),
                ),
                false,
            ),
            (
                "a scalar member above its maximum length",
                violation("contactId", ViolationKind::MaxLength(256)),
                false,
            ),
            (
                "a numeric member above its range",
                violation("maxResults", ViolationKind::MaxValue("100".to_string())),
                false,
            ),
        ];

        for (case, violated, unapplied) in rows {
            let found = is_unapplied(&violated);
            assert_eq!(
                found, unapplied,
                "case {case:?}: expected is_unapplied == {unapplied}, got {found}"
            );
        }
    }

    /// RULE: a refusal states the bound the request was measured against — a clause about an
    /// unapplied condition-list maximum is restated over this service's own ceiling, while
    /// every other clause keeps the bound the model declares.
    #[test]
    fn a_clause_about_the_unapplied_maximum_states_the_ceiling_instead() {
        let ceiling = i64::try_from(MAX_EVALUATED_CONDITIONS).unwrap_or(i64::MAX);
        // (case, the violation the walk reported, the maximum the clause must state)
        let rows: [(&str, Violation, i64); 3] = [
            (
                "the or-conditions list over its maximum",
                violation(
                    "listFilter.categoriesAttributeFilter.orConditions",
                    ViolationKind::MaxLength(25),
                ),
                ceiling,
            ),
            (
                "the nested tag conditions of an or-condition element",
                violation(
                    "listFilter.categoriesAttributeFilter.orConditions.1.member.tagConditions",
                    ViolationKind::MaxLength(25),
                ),
                ceiling,
            ),
            (
                "an element's tag key over its maximum length",
                violation(
                    "listFilter.categoriesAttributeFilter.tagCondition.tagKey",
                    ViolationKind::MaxLength(128),
                ),
                128,
            ),
        ];

        for (case, violated, expected) in rows {
            let stated = stated_over_the_ceiling(std::slice::from_ref(&violated));
            let kind = stated
                .first()
                .map(|violation| violation.kind.clone())
                .unwrap_or(ViolationKind::MissingRequiredMember);
            assert_eq!(
                kind,
                ViolationKind::MaxLength(expected),
                "case {case:?}: expected the clause to state {expected}, got {kind:?}"
            );
            assert_eq!(
                stated.first().map(|violation| violation.path.as_str()),
                Some(violated.path.as_str()),
                "case {case:?}: the member the clause is stated at must not change"
            );
        }
    }

    /// A body carrying `or_conditions` or-conditions of `tag_conditions` tag conditions each.
    fn carried(or_conditions: usize, tag_conditions: usize) -> Map<String, Value> {
        let conditions: Vec<Value> = (0..or_conditions)
            .map(|_| {
                ::serde_json::json!({
                    "TagConditions": (0..tag_conditions)
                        .map(|index| ::serde_json::json!({ "TagKey": format!("team-{index}") }))
                        .collect::<Vec<Value>>()
                })
            })
            .collect();
        let body = ::serde_json::json!({
            "InstanceId": "i",
            "ContactId": "c",
            "ListFilter": { "CategoriesAttributeFilter": { "OrConditions": conditions } },
        });
        body.as_object().cloned().unwrap_or_default()
    }

    /// RULE: a filter is evaluated only while the conditions it carries, counted over every one
    /// of its condition lists, stay within this service's own ceiling.
    ///
    /// The rows span what the count generalises over: which list the entries sit in, how they
    /// are spread across nesting, and each side of the ceiling.
    #[test]
    fn a_filter_is_evaluated_only_within_the_services_own_ceiling() {
        // (case, the body's members, whether the filter is evaluated)
        let rows: [(&str, Map<String, Value>, bool); 6] = [
            ("no filter at all", Map::new(), true),
            ("the largest filter recorded served", carried(26, 1), true),
            (
                "entries spread over nested lists, at the ceiling",
                carried(MAX_EVALUATED_CONDITIONS / 2, 1),
                true,
            ),
            (
                "entries spread over nested lists, just past the ceiling",
                carried(MAX_EVALUATED_CONDITIONS / 2 + 1, 1),
                false,
            ),
            (
                "or-conditions alone past the ceiling",
                carried(MAX_EVALUATED_CONDITIONS + 1, 0),
                false,
            ),
            (
                "the nested tag conditions of one or-condition past it",
                carried(1, MAX_EVALUATED_CONDITIONS),
                false,
            ),
        ];

        for (case, members, evaluated) in rows {
            let found = within_the_evaluated_ceiling(Some(&members));
            assert_eq!(
                found, evaluated,
                "case {case:?}: expected within_the_evaluated_ceiling == {evaluated} for \
                 {} entries, got {found}",
                carried_conditions(Some(&members))
            );
        }
    }

    /// RULE: a filter breaking no modelled maximum is refused all the same once it carries more
    /// condition entries than this service evaluates — the clause states that ceiling, at the
    /// member the filter was carried on, echoing the entries counted.
    ///
    /// The rows span what the rule generalises over: each side of the ceiling, filters the
    /// model's own maxima admit (at most 25 entries per condition list, each or-condition
    /// carrying a list of its own) as well as ones they do not, and which of the filter's lists
    /// the entries sit in.
    #[test]
    fn a_model_valid_filter_past_the_ceiling_states_the_ceilings_own_clause() {
        let ceiling = i64::try_from(MAX_EVALUATED_CONDITIONS).unwrap_or(i64::MAX);
        // (case, the body's members, the entries the clause must echo — none for a filter
        //  this service evaluates)
        let rows: [(&str, Map<String, Value>, Option<usize>); 6] = [
            ("no filter at all", Map::new(), None),
            ("a model-valid filter at the ceiling", carried(16, 15), None),
            (
                "the largest filter every modelled maximum admits",
                carried(25, 25),
                Some(650),
            ),
            (
                "a model-valid filter just past the ceiling",
                carried(17, 15),
                Some(272),
            ),
            (
                "entries spread over nested lists, past the ceiling",
                carried(MAX_EVALUATED_CONDITIONS / 2 + 1, 1),
                Some(MAX_EVALUATED_CONDITIONS + 2),
            ),
            (
                "the nested tag conditions of one or-condition past it",
                carried(1, MAX_EVALUATED_CONDITIONS),
                Some(MAX_EVALUATED_CONDITIONS + 1),
            ),
        ];

        for (case, members, echoed) in rows {
            let clause = clause_over_the_ceiling(Some(&members));
            let Some(entries) = echoed else {
                assert!(
                    clause.is_none(),
                    "case {case:?}: expected no clause for {} entries, got {clause:?}",
                    carried_conditions(Some(&members))
                );
                continue;
            };
            let clause = clause.unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the ceiling's own clause for {} entries, got none",
                    carried_conditions(Some(&members))
                )
            });
            assert_eq!(
                clause.kind,
                ViolationKind::MaxLength(ceiling),
                "case {case:?}: expected the clause to state the ceiling {ceiling}, got {:?}",
                clause.kind
            );
            assert_eq!(
                clause.path,
                path::member(LIST_FILTER_MEMBER),
                "case {case:?}: expected the clause at the member the filter was carried on, \
                 got {:?}",
                clause.path
            );
            assert_eq!(
                clause.value.as_deref(),
                Some(format!("{entries} items").as_str()),
                "case {case:?}: expected the entries counted to be echoed, got {:?}",
                clause.value
            );
        }
    }

    /// RULE: the count spans every condition list of the filter, whichever one the request used.
    #[test]
    fn every_condition_list_of_the_filter_is_counted() {
        // (case, the CategoriesAttributeFilter, the entries it carries)
        let rows: [(&str, Value, usize); 5] = [
            ("a single tag condition", ::serde_json::json!({ "TagCondition": {} }), 1),
            (
                "an and-condition with three tag conditions",
                ::serde_json::json!({ "AndCondition": { "TagConditions": [{}, {}, {}] } }),
                4,
            ),
            (
                "an and-condition with none",
                ::serde_json::json!({ "AndCondition": {} }),
                1,
            ),
            (
                "two or-conditions of two tag conditions each",
                ::serde_json::json!({
                    "OrConditions": [
                        { "TagConditions": [{}, {}] },
                        { "TagConditions": [{}, {}] },
                    ]
                }),
                6,
            ),
            ("an empty or-conditions list", ::serde_json::json!({ "OrConditions": [] }), 0),
        ];

        for (case, filter, expected) in rows {
            let body = ::serde_json::json!({ "ListFilter": { "CategoriesAttributeFilter": filter } });
            let members = body.as_object().cloned().unwrap_or_default();
            let counted = carried_conditions(Some(&members));
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected} condition entries, got {counted}"
            );
        }
    }
}
