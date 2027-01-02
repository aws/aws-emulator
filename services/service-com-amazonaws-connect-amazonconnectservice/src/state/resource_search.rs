// SPDX-License-Identifier: CC0-1.0

//! What a `Search*` of this service's control plane admits a stored resource by: the leaf
//! string condition, the tag conditions a search filter carries, and the AND/OR tree both
//! of them hang in.
//!
//! One concern, so one file. Every control-plane search of this service is modelled the same
//! way — a criteria shape holding `AndConditions`, `OrConditions` and a `StringCondition`
//! leaf, beside a search filter holding a `ControlPlaneTagFilter`
//! (`smithy_query(query="shape",shape="QuickConnectSearchCriteria,ControlPlaneTagFilter")`) —
//! so the rule that reads one is written once here and each search names only the fields
//! ITS resource publishes ([`SearchableFields`]).
//!
//! The reading of each part, and where it comes from:
//!
//! * A LEAF names a field and a value, and the comparison the model's own enum admits
//!   (`smithy_query(query="shape",shape="StringComparisonType")` -> STARTS_WITH, CONTAINS,
//!   EXACT) decides how the two are compared, on the value as the resource holds it.
//! * A DATETIME leaf, where the criteria shape models one, names a date property and the
//!   bounds it is compared against, read the same way ([`date_time_condition_admits`]).
//! * A TYPE leaf, where the criteria shape models one (a queue search's `QueueTypeCondition`),
//!   names the one value of the resource's own type it admits, compared against the type the
//!   resource holds ([`criteria_admits_typed`]).
//! * A HIERARCHY GROUP leaf, where the criteria or the attribute filter models one, names the
//!   group a match belongs to ([`hierarchy_group_condition_admits`]).
//! * A leaf of no kind above, which only one plane's criteria shape models, is read by that
//!   plane against the resource it knows and hung in this same tree ([`criteria_admits_by`]).
//! * `AndConditions` is "a list of conditions which would be applied together with an AND
//!   condition" and `OrConditions` the same with OR
//!   (`smithy_query(query="doc",shape="QuickConnectSearchCriteria",member="AndConditions")`),
//!   so a node admits a resource when every part it CARRIES admits it, and a list carrying
//!   no condition constrains nothing.
//! * A tag filter "accepts an OR of AND (List of List) input"
//!   (`smithy_query(query="doc",shape="ControlPlaneTagFilter")`), so the outer list is
//!   satisfied by any inner list all of whose conditions the resource's tags satisfy.
//!
//! A field the resource does not publish, and a condition naming no field at all, admit no
//! resource: a criteria the service cannot evaluate narrows the answer to nothing rather
//! than widening it to everything.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    CommonAttributeAndCondition, ControlPlaneAttributeFilter, ControlPlaneTagFilter,
    DateTimeCondition, HierarchyGroupCondition, StringCondition, TagCondition,
};

/// The comparison a `StringCondition` that names none is read as: the prefix match, the
/// comparison a search of a resource by the opening of its name makes
/// (`com.amazonaws.connect#StringComparisonType`, whose member the model leaves optional and
/// documents no default for).
pub const DEFAULT_STRING_COMPARISON: &str = "STARTS_WITH";

/// How many levels of a criteria tree are evaluated. The tree comes from the request, so its
/// depth is the caller's to choose; the walk below is recursive, and this is what keeps the
/// work one request can drive — and the stack it is driven on — finite. A node deeper than
/// this is not evaluated, and so admits nothing.
pub const SEARCH_CRITERIA_DEPTH: usize = 16;

/// A resource's searchable fields: each `FieldName` the model documents for that resource's
/// search criteria, paired with the value this resource holds for it, or `None` where the
/// resource carries none (an absent description is a field no condition on it admits).
pub type SearchableFields<'a> = &'a [(&'a str, Option<&'a str>)];

/// A resource's searchable DATE fields, read the same way: each datetime property name paired
/// with the instant this resource holds for it, or `None` where it holds none. A resource
/// whose search criteria models no datetime leaf publishes none of these.
pub type SearchableDates<'a> = &'a [(&'a str, Option<SystemTime>)];

/// The comparison a `DateTimeCondition` that names none is read as: the range the condition's
/// own two bounds describe (`com.amazonaws.connect#DateTimeComparisonType`, whose member the
/// model leaves optional and documents no default for, declares `RANGE` for exactly that
/// reading), so a condition carrying both bounds admits the instants between them and one
/// carrying a single bound admits on that bound alone.
pub const DEFAULT_DATE_TIME_COMPARISON: &str = "RANGE";

/// One node of a search criteria tree, as every `Search*` criteria shape of this service is
/// modelled: sub-conditions joined by AND, sub-conditions joined by OR, and a string
/// condition leaf. Each search's own criteria type implements it, so the walk below is
/// written once for all of them.
pub trait SearchCriteria: Sized {
    /// The sub-conditions that all have to admit a resource, empty where the node carries
    /// none.
    fn and_conditions(&self) -> &[Self];
    /// The sub-conditions any one of which admits a resource, empty where the node carries
    /// none.
    fn or_conditions(&self) -> &[Self];
    /// The leaf condition this node compares a field by, where it carries one.
    fn string_condition(&self) -> Option<&StringCondition>;
    /// The leaf condition this node compares a DATETIME property by, where the criteria shape
    /// models one at all and the node carries it. A criteria shape the model gives no
    /// datetime leaf carries none, which is what this default says.
    fn date_time_condition(&self) -> Option<&DateTimeCondition> {
        None
    }
    /// The one value of the resource's own TYPE this node admits, where the criteria shape
    /// models such a leaf at all and the node carries it. A criteria shape the model gives no
    /// type leaf carries none, which is what this default says.
    fn type_condition(&self) -> Option<&str> {
        None
    }
}

/// Whether `criteria` admits a resource whose searchable fields are `fields`.
///
/// Every part the node carries has to admit it, and a part it does not carry says nothing —
/// so an empty criteria admits every resource, which is what makes a search without criteria
/// a listing of the collection.
#[must_use]
pub fn criteria_admits<C: SearchCriteria>(criteria: &C, fields: SearchableFields<'_>) -> bool {
    criteria_admits_dated(criteria, fields, &[])
}

/// [`criteria_admits`] for a resource whose criteria shape models a TYPE leaf as well: the same
/// walk, with every node's type leaf read against `held_type`, the value the resource holds for
/// its own type.
///
/// One walk reads every leaf of a node, so a type leaf under an `AndConditions` or
/// `OrConditions` entry narrows that entry exactly as the string leaf beside it does.
#[must_use]
pub fn criteria_admits_typed<C: SearchCriteria>(
    criteria: &C,
    fields: SearchableFields<'_>,
    held_type: Option<&str>,
) -> bool {
    admits(criteria, fields, &[], held_type, SEARCH_CRITERIA_DEPTH)
}

/// [`criteria_admits`] for a resource that publishes DATETIME properties as well: the same
/// walk, with the node's datetime leaf read against `dates`.
///
/// The two entry points are one rule: a resource whose criteria shape models no datetime leaf
/// publishes no date fields and reaches this through [`criteria_admits`] with none.
#[must_use]
pub fn criteria_admits_dated<C: SearchCriteria>(
    criteria: &C,
    fields: SearchableFields<'_>,
    dates: SearchableDates<'_>,
) -> bool {
    admits(criteria, fields, dates, None, SEARCH_CRITERIA_DEPTH)
}

/// Whether `criteria` admits a resource whose own LEAF conditions `leaf_admits` reads.
///
/// The TREE is the same for every plane — sub-conditions joined with AND, sub-conditions joined
/// with OR, and the leaves a node carries — so the walk is written once here and `leaf_admits`
/// says what ONE plane's leaves mean for the resource they are read against: handed a node, it
/// answers whether every leaf that node carries admits it. The entry points above read the
/// string, datetime and type leaves through this; a plane whose criteria shape models a leaf
/// beyond them (a user search's hierarchy-group and list conditions) states its own reading and
/// reaches the same walk.
#[must_use]
pub fn criteria_admits_by<C: SearchCriteria>(
    criteria: &C,
    leaf_admits: &impl Fn(&C) -> bool,
) -> bool {
    admits_by(criteria, leaf_admits, SEARCH_CRITERIA_DEPTH)
}

/// [`criteria_admits_dated`] with the depth still left to walk; a node past
/// [`SEARCH_CRITERIA_DEPTH`] admits nothing.
fn admits<C: SearchCriteria>(
    criteria: &C,
    fields: SearchableFields<'_>,
    dates: SearchableDates<'_>,
    held_type: Option<&str>,
    budget: usize,
) -> bool {
    admits_by(
        criteria,
        &|node: &C| {
            node.string_condition()
                .is_none_or(|condition| string_condition_admits(condition, fields))
                && node
                    .date_time_condition()
                    .is_none_or(|condition| date_time_condition_admits(condition, dates))
                && node
                    .type_condition()
                    .is_none_or(|wanted| held_type == Some(wanted))
        },
        budget,
    )
}

/// [`criteria_admits_by`] with the depth still left to walk; a node past
/// [`SEARCH_CRITERIA_DEPTH`] admits nothing.
fn admits_by<C: SearchCriteria>(
    criteria: &C,
    leaf_admits: &impl Fn(&C) -> bool,
    budget: usize,
) -> bool {
    let Some(deeper) = budget.checked_sub(1) else {
        return false;
    };
    let and = criteria.and_conditions();
    let or = criteria.or_conditions();
    leaf_admits(criteria)
        && (and
            .is_empty()
            || and
                .iter()
                .all(|child| admits_by(child, leaf_admits, deeper)))
        && (or.is_empty()
            || or
                .iter()
                .any(|child| admits_by(child, leaf_admits, deeper)))
}

/// Whether the leaf `condition` admits a resource whose searchable fields are `fields`.
///
/// The field is the one the condition names, matched against the names the resource
/// publishes without regard to case, so the documented spelling and the member's own both
/// name it. The value is compared as the resource holds it, the way the comparison the
/// condition names reads it; a condition naming no field, or a field this resource does not
/// publish or holds no value for, admits nothing.
///
/// A resource publishes one entry per value it holds under a name, so a condition on a field
/// whose member is a LIST (the security profiles a user is granted) is admitted by ANY of the
/// values it holds there — as a read of that resource reports all of them.
#[must_use]
pub fn string_condition_admits(
    condition: &StringCondition,
    fields: SearchableFields<'_>,
) -> bool {
    let Some(field_name) = condition.field_name.as_deref() else {
        return false;
    };
    let value = condition.value.as_deref().unwrap_or_default();
    let comparison = condition
        .comparison_type
        .as_deref()
        .unwrap_or(DEFAULT_STRING_COMPARISON);
    fields
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case(field_name))
        .filter_map(|(_, held)| *held)
        .any(|held| match comparison {
            "EXACT" => held == value,
            "CONTAINS" => held.contains(value),
            "STARTS_WITH" => held.starts_with(value),
            "RELEVANCE" => relevance_admits(held, value),
            // The member targets an enum, so the request boundary has already refused every
            // value but the four above by the time a handler asks this.
            _ => false,
        })
}

/// The characters a `RELEVANCE` comparison reads as word separators, from the model's own list
/// of them
/// (`smithy_query(query="doc",shape="SearchTaskTemplatesRequest",member="SearchCriteria")` ->
/// "Supported delimiters include space, tab, newline, hyphen, forward slash, and backslash. They
/// also include pipe, parentheses, brackets, and curly braces. Other supported delimiters are
/// <, >, \", !, ?, #, @, &, *, +, =, %, ^, ~, comma, and semicolon.").
pub const RELEVANCE_DELIMITERS: &[char] = &[
    ' ', '\t', '\n', '-', '/', '\\', '|', '(', ')', '[', ']', '{', '}', '<', '>', '"', '!', '?',
    '#', '@', '&', '*', '+', '=', '%', '^', '~', ',', ';',
];

/// Whether a `RELEVANCE` comparison of `value` admits the value `held` a resource holds: every
/// word of the value is a word of it.
///
/// A WORD is a run of characters between the delimiters above, which is what the comparison
/// works over — it "cannot find words that are not separated by a supported delimiter" — so a
/// value that is only part of a word admits nothing here while `CONTAINS` beside it admits that
/// same value, and a value naming no word at all (empty, or delimiters alone) names nothing to
/// find and admits nothing.
fn relevance_admits(held: &str, value: &str) -> bool {
    let mut wanted = value
        .split(RELEVANCE_DELIMITERS)
        .filter(|word| !word.is_empty())
        .peekable();
    if wanted.peek().is_none() {
        return false;
    }
    wanted.all(|word| {
        held.split(RELEVANCE_DELIMITERS)
            .any(|held_word| held_word == word)
    })
}

/// Whether the datetime leaf `condition` admits a resource whose date properties are `dates`.
///
/// Read exactly as the string leaf above is read, on the instant the resource holds rather
/// than on a string: the property is the one the condition names, matched without regard to
/// case; a condition naming no property, or one this resource does not publish or holds no
/// instant for, admits nothing. The comparison the condition names
/// (`smithy_query(query="shape",shape="DateTimeComparisonType")` -> GREATER_THAN, LESS_THAN,
/// GREATER_THAN_OR_EQUAL_TO, LESS_THAN_OR_EQUAL_TO, EQUAL_TO, RANGE) decides which of its two
/// bounds it is compared against, and a comparison that needs a bound the condition does not
/// carry admits nothing. A condition naming no comparison is read as
/// [`DEFAULT_DATE_TIME_COMPARISON`].
///
/// Both sides are compared at the MILLISECOND the wire carries: a stored instant reaches the
/// wire truncated to milliseconds ([`super::to_date_time`]), so the comparison is made on the
/// same value a read of the resource reports.
#[must_use]
pub fn date_time_condition_admits(
    condition: &DateTimeCondition,
    dates: SearchableDates<'_>,
) -> bool {
    let Some(field_name) = condition.field_name.as_deref() else {
        return false;
    };
    let Some((_, held)) = dates
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(field_name))
    else {
        return false;
    };
    let Some(held) = held.map(epoch_millis) else {
        return false;
    };
    let minimum = condition.min_value.as_deref().and_then(parse_date_time);
    let maximum = condition.max_value.as_deref().and_then(parse_date_time);
    match condition
        .comparison_type
        .as_deref()
        .unwrap_or(DEFAULT_DATE_TIME_COMPARISON)
    {
        "GREATER_THAN" => minimum.is_some_and(|minimum| held > minimum),
        "GREATER_THAN_OR_EQUAL_TO" => minimum.is_some_and(|minimum| held >= minimum),
        "LESS_THAN" => maximum.is_some_and(|maximum| held < maximum),
        "LESS_THAN_OR_EQUAL_TO" => maximum.is_some_and(|maximum| held <= maximum),
        "EQUAL_TO" => minimum.is_some_and(|minimum| held == minimum),
        // The range the condition's own bounds describe: each bound it carries has to admit
        // the instant, and a range carrying neither describes no range at all.
        "RANGE" => {
            (minimum.is_some() || maximum.is_some())
                && minimum.is_none_or(|minimum| held >= minimum)
                && maximum.is_none_or(|maximum| held <= maximum)
        }
        // The member targets an enum, so the request boundary has already refused every value
        // but those above by the time a handler asks this.
        _ => false,
    }
}

/// An instant as the milliseconds since the epoch the wire carries it as.
fn epoch_millis(at: SystemTime) -> i64 {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX)
}

/// A `DateTimeFormat` bound as the milliseconds since the epoch it names, or `None` for one
/// this service cannot read as an instant.
///
/// The modelled pattern leaves the zone designator optional
/// (`smithy_query(query="shape",shape="DateTimeCondition")` ->
/// `^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{3})?Z?$`), and the instants it names are UTC, so
/// a value sent without it is read as the UTC instant it spells. The parsing itself is the
/// timestamp reader of the SDK's own types rather than a hand-written one.
fn parse_date_time(value: &str) -> Option<i64> {
    let utc = if value.ends_with('Z') {
        value.to_string()
    } else {
        format!("{value}Z")
    };
    let parsed = ::aws_smithy_types::DateTime::from_str(
        &utc,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .ok()?;
    parsed.to_millis().ok()
}

/// Whether the tag conditions `filter` carries admit a resource carrying `tags`.
///
/// As [`criteria_admits`] reads a criteria node: every part the filter carries has to admit
/// the resource, the outer list of the OR-of-AND input is satisfied by any one of its inner
/// lists, and a list carrying no condition constrains nothing.
#[must_use]
pub fn tag_filter_admits(
    filter: &ControlPlaneTagFilter,
    tags: &BTreeMap<String, String>,
) -> bool {
    let and = filter.and_conditions.as_deref().unwrap_or_default();
    let or = filter.or_conditions.as_deref().unwrap_or_default();
    filter
        .tag_condition
        .as_ref()
        .is_none_or(|condition| tag_condition_admits(condition, tags))
        && (and.is_empty()
            || and
                .iter()
                .all(|condition| tag_condition_admits(condition, tags)))
        && (or.is_empty()
            || or.iter().any(|group| {
                group
                    .iter()
                    .all(|condition| tag_condition_admits(condition, tags))
            }))
}

/// Whether one tag condition admits a resource carrying `tags`: the resource has to carry the
/// key the condition names, with the value it names where it names one. A condition naming no
/// key admits nothing.
#[must_use]
pub fn tag_condition_admits(condition: &TagCondition, tags: &BTreeMap<String, String>) -> bool {
    let Some(key) = condition.tag_key.as_deref() else {
        return false;
    };
    let Some(held) = tags.get(key) else {
        return false;
    };
    condition
        .tag_value
        .as_deref()
        .is_none_or(|value| held == value)
}

/// One AND node of a search filter's ATTRIBUTE conditions: the tag conditions a resource has to
/// satisfy together.
///
/// The model declares one such node per plane that carries an attribute filter
/// (`CommonAttributeAndCondition`, `TaskTemplateAttributeAndCondition`), each holding the same
/// `TagConditions` list, so each implements this and the walk below is written once.
pub trait AttributeAndCondition {
    /// The tag conditions this node joins with AND, empty where it carries none.
    fn tag_conditions(&self) -> &[TagCondition];

    /// The HIERARCHY GROUP condition this node joins with those tag conditions, where its own
    /// plane models one and the node carries it. A plane whose AND node models none carries
    /// none, which is what this default says.
    fn hierarchy_group_condition(&self) -> Option<&HierarchyGroupCondition> {
        None
    }
}

/// A search filter's attribute conditions: an OR of AND nodes, one AND node, and a single tag
/// condition, as every attribute filter of this service is modelled
/// (`smithy_query(query="shape",shape="ControlPlaneAttributeFilter,TaskTemplateAttributeFilter")`).
///
/// The same OR-of-AND reading as [`tag_filter_admits`] gives a `ControlPlaneTagFilter`, over a
/// shape that nests its inner lists in a structure instead of a list of lists.
pub trait AttributeFilter {
    /// The AND node type this filter's own plane declares.
    type And: AttributeAndCondition;
    /// The AND nodes any one of which admits a resource, empty where the filter carries none.
    fn or_conditions(&self) -> &[Self::And];
    /// The AND node every condition of which has to admit a resource, where the filter carries
    /// one.
    fn and_condition(&self) -> Option<&Self::And>;
    /// The single tag condition that has to admit a resource, where the filter carries one.
    fn tag_condition(&self) -> Option<&TagCondition>;

    /// The single HIERARCHY GROUP condition that has to admit a resource, where this filter's
    /// own plane models one and it carries it. A plane whose filter models none carries none,
    /// which is what this default says.
    fn hierarchy_group_condition(&self) -> Option<&HierarchyGroupCondition> {
        None
    }
}

/// Whether the attribute conditions `filter` carries admit a resource carrying `tags`.
///
/// Read exactly as [`tag_filter_admits`] reads a tag filter: every part the filter CARRIES has
/// to admit the resource, the OR list is satisfied by any one of its AND nodes, and a part it
/// does not carry — an absent member or a node holding no condition — constrains nothing.
#[must_use]
pub fn attribute_filter_admits<F: AttributeFilter>(
    filter: &F,
    tags: &BTreeMap<String, String>,
) -> bool {
    attribute_filter_admits_in_hierarchy(filter, tags, None)
}

/// [`attribute_filter_admits`] for a plane whose filter models a HIERARCHY GROUP condition as
/// well: the same walk, with every such condition read against `hierarchy_group_id`, the group
/// the resource belongs to.
///
/// The two entry points are one rule: a plane whose filter models no hierarchy condition carries
/// none and reaches this through [`attribute_filter_admits`] with no group.
#[must_use]
pub fn attribute_filter_admits_in_hierarchy<F: AttributeFilter>(
    filter: &F,
    tags: &BTreeMap<String, String>,
    hierarchy_group_id: Option<&str>,
) -> bool {
    let or = filter.or_conditions();
    filter
        .tag_condition()
        .is_none_or(|condition| tag_condition_admits(condition, tags))
        && filter
            .hierarchy_group_condition()
            .is_none_or(|condition| {
                hierarchy_group_condition_admits(condition, hierarchy_group_id)
            })
        && filter
            .and_condition()
            .is_none_or(|and| and_condition_admits(and, tags, hierarchy_group_id))
        && (or.is_empty()
            || or
                .iter()
                .any(|and| and_condition_admits(and, tags, hierarchy_group_id)))
}

/// Whether every condition one AND node carries admits a resource carrying `tags` and belonging
/// to `hierarchy_group_id`. A node carrying none constrains nothing.
fn and_condition_admits<A: AttributeAndCondition>(
    and: &A,
    tags: &BTreeMap<String, String>,
    hierarchy_group_id: Option<&str>,
) -> bool {
    and.tag_conditions()
        .iter()
        .all(|condition| tag_condition_admits(condition, tags))
        && and.hierarchy_group_condition().is_none_or(|condition| {
            hierarchy_group_condition_admits(condition, hierarchy_group_id)
        })
}

/// Whether a hierarchy group condition admits a resource belonging to `hierarchy_group_id`.
///
/// The condition names ONE group, and its match type
/// (`smithy_query(query="shape",shape="HierarchyGroupMatchType")` -> EXACT, WITH_CHILD_GROUPS)
/// says whether the groups BELOW the named one are admitted as well. No group this service
/// holds lies below another — an instance's user hierarchy is stored nowhere, so nothing is any
/// group's child — which leaves the two readings agreeing on the group the condition names. A
/// condition naming no group, and a resource belonging to none, admit nothing, the reading every
/// condition this search cannot evaluate gets.
#[must_use]
pub fn hierarchy_group_condition_admits(
    condition: &HierarchyGroupCondition,
    hierarchy_group_id: Option<&str>,
) -> bool {
    condition
        .value
        .as_deref()
        .is_some_and(|value| hierarchy_group_id == Some(value))
}

impl AttributeAndCondition for CommonAttributeAndCondition {
    fn tag_conditions(&self) -> &[TagCondition] {
        self.tag_conditions.as_deref().unwrap_or_default()
    }
}

impl AttributeFilter for ControlPlaneAttributeFilter {
    type And = CommonAttributeAndCondition;

    fn or_conditions(&self) -> &[Self::And] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn and_condition(&self) -> Option<&Self::And> {
        self.and_condition.as_ref()
    }

    fn tag_condition(&self) -> Option<&TagCondition> {
        self.tag_condition.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::ops::types::QuickConnectSearchCriteria;

    /// A leaf condition on `field`, comparing `value` the way `comparison` names.
    fn leaf(field: &str, value: &str, comparison: Option<&str>) -> StringCondition {
        StringCondition {
            field_name: Some(field.to_string()),
            value: Some(value.to_string()),
            comparison_type: comparison.map(str::to_string),
        }
    }

    /// The fields one resource publishes, for the rows below.
    fn fields<'a>(name: &'a str, description: Option<&'a str>) -> [(&'a str, Option<&'a str>); 2] {
        [("name", Some(name)), ("description", description)]
    }

    /// RULE: a leaf condition admits a resource when the field it names holds a value the
    /// comparison it names admits, and nothing else does.
    ///
    /// The rows cross the three comparisons the model's enum declares with the ways a value
    /// can relate to the one held (equal, a prefix, inside it, absent from it), plus the
    /// comparison left out, a field the resource does not publish and a field it holds no
    /// value for.
    #[test]
    fn a_leaf_condition_admits_what_its_comparison_admits() {
        let held = fields("Transfer to Sales", None);
        let cases: [(&str, StringCondition, bool); 10] = [
            ("exact, equal", leaf("name", "Transfer to Sales", Some("EXACT")), true),
            ("exact, a prefix", leaf("name", "Transfer", Some("EXACT")), false),
            ("starts with, a prefix", leaf("name", "Transfer", Some("STARTS_WITH")), true),
            ("starts with, inside", leaf("name", "to Sales", Some("STARTS_WITH")), false),
            ("contains, inside", leaf("name", "to Sales", Some("CONTAINS")), true),
            ("contains, absent", leaf("name", "Marketing", Some("CONTAINS")), false),
            ("no comparison, a prefix", leaf("name", "Transfer", None), true),
            ("no comparison, inside", leaf("name", "to Sales", None), false),
            ("a field the resource does not publish", leaf("arn", "Transfer", Some("CONTAINS")), false),
            ("a field it holds no value for", leaf("description", "", Some("CONTAINS")), false),
        ];
        for (case, condition, expected) in cases {
            let actual = string_condition_admits(&condition, &held);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual} for {condition:?}"
            );
        }
    }

    /// RULE: a criteria node admits a resource when every part it carries admits it — an AND
    /// list all of its children, an OR list any one of them — and a part it does not carry
    /// says nothing.
    #[test]
    fn a_criteria_node_joins_the_parts_it_carries() {
        let held = fields("Transfer to Sales", Some("the sales queue"));
        let node = |string_condition: Option<StringCondition>,
                    and: Option<Vec<QuickConnectSearchCriteria>>,
                    or: Option<Vec<QuickConnectSearchCriteria>>| {
            QuickConnectSearchCriteria {
                string_condition,
                and_conditions: and,
                or_conditions: or,
            }
        };
        let on = |field: &str, value: &str| {
            node(Some(leaf(field, value, Some("CONTAINS"))), None, None)
        };
        let cases: [(&str, QuickConnectSearchCriteria, bool); 8] = [
            ("nothing at all", node(None, None, None), true),
            ("a leaf that admits", on("name", "Sales"), true),
            ("a leaf that does not", on("name", "Marketing"), false),
            (
                "AND of two that admit",
                node(None, Some(vec![on("name", "Sales"), on("description", "queue")]), None),
                true,
            ),
            (
                "AND where one does not",
                node(None, Some(vec![on("name", "Sales"), on("description", "flow")]), None),
                false,
            ),
            (
                "OR where one admits",
                node(None, None, Some(vec![on("name", "Marketing"), on("description", "queue")])),
                true,
            ),
            (
                "OR where neither does",
                node(None, None, Some(vec![on("name", "Marketing"), on("description", "flow")])),
                false,
            ),
            (
                "an empty list beside a leaf that admits",
                node(Some(leaf("name", "Sales", Some("CONTAINS"))), Some(Vec::new()), Some(Vec::new())),
                true,
            ),
        ];
        for (case, criteria, expected) in cases {
            let actual = criteria_admits(&criteria, &held);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual}"
            );
        }
    }

    /// RULE: a tag filter admits a resource whose tags satisfy every part it carries, its
    /// OR-of-AND input being satisfied by any one inner list.
    #[test]
    fn a_tag_filter_reads_an_or_of_and_input() {
        let tags: BTreeMap<String, String> = [("team", "sales"), ("tier", "gold")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let condition = |key: &str, value: Option<&str>| TagCondition {
            tag_key: Some(key.to_string()),
            tag_value: value.map(str::to_string),
        };
        let filter = |tag_condition: Option<TagCondition>,
                      and: Option<Vec<TagCondition>>,
                      or: Option<Vec<Vec<TagCondition>>>| ControlPlaneTagFilter {
            tag_condition,
            and_conditions: and,
            or_conditions: or,
        };
        let cases: [(&str, ControlPlaneTagFilter, bool); 7] = [
            ("nothing at all", filter(None, None, None), true),
            ("one condition it carries", filter(Some(condition("team", Some("sales"))), None, None), true),
            ("a value it does not hold", filter(Some(condition("team", Some("support"))), None, None), false),
            ("a key alone", filter(Some(condition("tier", None)), None, None), true),
            ("a key it does not carry", filter(Some(condition("owner", None)), None, None), false),
            (
                "AND of both tags",
                filter(None, Some(vec![condition("team", Some("sales")), condition("tier", Some("gold"))]), None),
                true,
            ),
            (
                "OR where the second inner list holds",
                filter(
                    None,
                    None,
                    Some(vec![
                        vec![condition("team", Some("support"))],
                        vec![condition("tier", Some("gold"))],
                    ]),
                ),
                true,
            ),
        ];
        for (case, filter, expected) in cases {
            let actual = tag_filter_admits(&filter, &tags);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual}"
            );
        }
    }

    /// RULE: a datetime leaf admits a resource when the property it names holds an instant the
    /// comparison it names admits of the bounds it carries, and nothing else does.
    ///
    /// The rows cross the six comparisons the model's enum declares with an instant below, at
    /// and above the bound, plus a comparison whose bound the condition does not carry, a
    /// condition naming no comparison, a property the resource does not publish and one it
    /// holds no instant for. The bound is spelled both with and without the zone designator
    /// the modelled pattern leaves optional.
    #[test]
    fn a_date_time_condition_admits_what_its_comparison_admits() {
        let at = |millis: u64| SystemTime::UNIX_EPOCH + Duration::from_millis(millis);
        // 2020-01-01T00:00:00Z, and the instants either side of it.
        let bound_millis = 1_577_836_800_000;
        let held: [(&str, Option<SystemTime>); 2] =
            [("createdTime", Some(at(bound_millis))), ("endedTime", None)];
        let leaf = |comparison: Option<&str>, minimum: Option<&str>, maximum: Option<&str>| {
            DateTimeCondition {
                field_name: Some("createdTime".to_string()),
                min_value: minimum.map(str::to_string),
                max_value: maximum.map(str::to_string),
                comparison_type: comparison.map(str::to_string),
            }
        };
        let earlier = "2019-12-31T23:59:59Z";
        let same = "2020-01-01T00:00:00Z";
        let same_without_zone = "2020-01-01T00:00:00";
        let later = "2020-01-02T00:00:00Z";

        let cases: [(&str, DateTimeCondition, bool); 14] = [
            ("greater than an earlier bound", leaf(Some("GREATER_THAN"), Some(earlier), None), true),
            ("greater than the same instant", leaf(Some("GREATER_THAN"), Some(same), None), false),
            (
                "greater than or equal to the same instant",
                leaf(Some("GREATER_THAN_OR_EQUAL_TO"), Some(same), None),
                true,
            ),
            (
                "greater than or equal to a later bound",
                leaf(Some("GREATER_THAN_OR_EQUAL_TO"), Some(later), None),
                false,
            ),
            ("less than a later bound", leaf(Some("LESS_THAN"), None, Some(later)), true),
            ("less than the same instant", leaf(Some("LESS_THAN"), None, Some(same)), false),
            (
                "less than or equal to the same instant",
                leaf(Some("LESS_THAN_OR_EQUAL_TO"), None, Some(same)),
                true,
            ),
            ("equal to the same instant", leaf(Some("EQUAL_TO"), Some(same), None), true),
            (
                "equal to the same instant without its zone designator",
                leaf(Some("EQUAL_TO"), Some(same_without_zone), None),
                true,
            ),
            ("equal to a later bound", leaf(Some("EQUAL_TO"), Some(later), None), false),
            (
                "a range the instant sits inside",
                leaf(Some("RANGE"), Some(earlier), Some(later)),
                true,
            ),
            (
                "a range that ends before it",
                leaf(Some("RANGE"), Some(earlier), Some(earlier)),
                false,
            ),
            (
                "a comparison whose bound the condition does not carry",
                leaf(Some("GREATER_THAN"), None, Some(later)),
                false,
            ),
            ("no comparison at all, inside the bounds", leaf(None, Some(earlier), Some(later)), true),
        ];
        for (case, condition, expected) in cases {
            let actual = date_time_condition_admits(&condition, &held);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual} for {condition:?}"
            );
        }

        // A property the resource does not publish, and one it holds no instant for, admit
        // nothing however the condition compares them.
        for field in ["startedTime", "endedTime"] {
            let condition = DateTimeCondition {
                field_name: Some(field.to_string()),
                min_value: Some(earlier.to_string()),
                max_value: Some(later.to_string()),
                comparison_type: Some("RANGE".to_string()),
            };
            assert!(
                !date_time_condition_admits(&condition, &held),
                "case {field:?}: a property with no instant admits nothing"
            );
        }
    }

    /// RULE: a `RELEVANCE` leaf admits a resource when every word of its value is a WORD of the
    /// value the field holds, words being what the delimiters the model lists separate.
    ///
    /// The rows differ along where the value sits in the held value (a whole word, part of one,
    /// several words, a word a delimiter other than the space separates), and along the value
    /// naming no word at all. The comparison beside it that does not read word boundaries,
    /// `CONTAINS`, is asserted on the row a word boundary rejects.
    #[test]
    fn a_relevance_condition_admits_a_whole_word() {
        let held = fields("Escalation to Sales/Marketing", Some("after-hours line"));
        let cases: [(&str, &str, &str, bool); 9] = [
            ("a whole word", "name", "Escalation", true),
            ("part of a word", "name", "Escal", false),
            ("a word a forward slash separates", "name", "Marketing", true),
            (
                "a value whose own delimiter splits it into two words it holds",
                "name",
                "Sales/Marketing",
                true,
            ),
            ("two words of it", "name", "Escalation Sales", true),
            ("one word of it and one not", "name", "Escalation Support", false),
            ("a word a hyphen separates", "description", "hours", true),
            ("no word at all", "name", "", false),
            ("delimiters alone", "name", " /", false),
        ];
        for (case, field, value, expected) in cases {
            let condition = leaf(field, value, Some("RELEVANCE"));
            let actual = string_condition_admits(&condition, &held);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual} for {condition:?}"
            );
        }
        // The comparison beside it that does not care about word boundaries: a value sitting
        // INSIDE a word is admitted by CONTAINS and by nothing above.
        let inside = leaf("name", "Escal", Some("CONTAINS"));
        let actual = string_condition_admits(&inside, &held);
        assert!(
            actual,
            "case \"part of a word under CONTAINS\": expected admitted=true, got {actual}"
        );
    }

    /// RULE: an attribute filter admits a resource whose tags satisfy every part it carries, its
    /// OR of AND nodes being satisfied by any one node.
    ///
    /// The rows are the three forms the filter takes — one condition, one AND node and an OR of
    /// AND nodes — plus a filter carrying nothing, a node carrying no condition, and tags the
    /// resource does not carry.
    #[test]
    fn an_attribute_filter_reads_an_or_of_and_nodes() {
        let tags: BTreeMap<String, String> = [("team", "sales"), ("tier", "gold")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let condition = |key: &str, value: Option<&str>| TagCondition {
            tag_key: Some(key.to_string()),
            tag_value: value.map(str::to_string),
        };
        let and = |conditions: Vec<TagCondition>| CommonAttributeAndCondition {
            tag_conditions: Some(conditions),
        };
        let filter = |tag_condition: Option<TagCondition>,
                      and_condition: Option<CommonAttributeAndCondition>,
                      or: Option<Vec<CommonAttributeAndCondition>>| {
            ControlPlaneAttributeFilter {
                tag_condition,
                and_condition,
                or_conditions: or,
            }
        };
        let cases: [(&str, ControlPlaneAttributeFilter, bool); 7] = [
            ("nothing at all", filter(None, None, None), true),
            (
                "one condition it carries",
                filter(Some(condition("team", Some("sales"))), None, None),
                true,
            ),
            (
                "a value it does not hold",
                filter(Some(condition("team", Some("support"))), None, None),
                false,
            ),
            (
                "an AND node of both tags",
                filter(
                    None,
                    Some(and(vec![
                        condition("team", Some("sales")),
                        condition("tier", Some("gold")),
                    ])),
                    None,
                ),
                true,
            ),
            (
                "an AND node where one condition does not hold",
                filter(
                    None,
                    Some(and(vec![
                        condition("team", Some("sales")),
                        condition("owner", None),
                    ])),
                    None,
                ),
                false,
            ),
            (
                "an OR where the second node holds",
                filter(
                    None,
                    None,
                    Some(vec![
                        and(vec![condition("team", Some("support"))]),
                        and(vec![condition("tier", Some("gold"))]),
                    ]),
                ),
                true,
            ),
            (
                "an AND node carrying no condition",
                filter(None, Some(and(Vec::new())), None),
                true,
            ),
        ];
        for (case, filter, expected) in cases {
            let actual = attribute_filter_admits(&filter, &tags);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual}"
            );
        }
    }

    /// RULE: a criteria tree deeper than the walk evaluates admits nothing, so a request
    /// cannot drive an unbounded walk.
    #[test]
    fn a_tree_deeper_than_the_walk_admits_nothing() {
        let held = fields("Transfer to Sales", None);
        let mut criteria = QuickConnectSearchCriteria {
            string_condition: Some(leaf("name", "Transfer", Some("STARTS_WITH"))),
            and_conditions: None,
            or_conditions: None,
        };
        // Each wrap is one more level between the root and the leaf that admits.
        for depth in 1..=SEARCH_CRITERIA_DEPTH + 1 {
            criteria = QuickConnectSearchCriteria {
                string_condition: None,
                and_conditions: Some(vec![criteria]),
                or_conditions: None,
            };
            let expected = depth < SEARCH_CRITERIA_DEPTH;
            let actual = criteria_admits(&criteria, &held);
            assert_eq!(
                actual, expected,
                "case {depth} levels: expected admitted={expected}, got {actual}"
            );
        }
    }
}
