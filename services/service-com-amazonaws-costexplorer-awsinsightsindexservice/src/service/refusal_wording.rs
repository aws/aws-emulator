// SPDX-License-Identifier: CC0-1.0

//! How Cost Explorer words a request the framework refused before any handler ran.
//!
//! The boundary validator reports WHAT a request failed — a member the shape requires and
//! the request did not carry, or a value outside a declared constraint — and leaves the
//! sentence to the service. Cost Explorer answers one of two sentences, so both are chosen
//! here:
//!
//! * the GENERIC constraint report the framework renders ("1 validation error detected:
//!   Value '<value>' at '<member path>' failed to satisfy constraint: <requirement>"),
//!   which is what the service answers for nearly every member;
//! * the service's OWN sentence, for the few members whose rule it explains in its own
//!   words. Such a sentence carries no member path and no constraint vocabulary; it names
//!   the member, the accepted format or the admissible values when the service's text does.
//!
//! Which of the two a member takes is wire behaviour that no model records, so each member
//! answered in the service's own words is one row of [`service_sentence`] and every other
//! member keeps the framework's report. Both halves live in this one module so a row cannot
//! be added for a member without seeing what the rest of the surface answers.
//!
//! The GENERIC report differs from the framework's rendering of it in two ways, both about a
//! member whose type is a COLLECTION, and both needing the REQUEST rather than the
//! violations alone: a constraint broken by one of a list's ELEMENTS is stated once at the
//! list member over the whole set that list's element shape declares, and the value such a
//! clause quotes — like the value a clause about the list's own `@length` quotes — is the
//! list itself rather than the boundary walk's count of its elements. [`request_refusal`] is
//! that path, reached for every modelled operation through `crate::service`'s own wrapper,
//! and the grouping and the aggregate wrapper are the TREE's
//! (`service_common::validation_message`) rather than this crate's. [`service_refusal`] is
//! the same wording for a refusal that reaches the centralized walk with the violations
//! alone, which can state neither of those two — nor the two sentences a served OPERATION
//! decides (`super::served_operation`).
//!
//! Two more things about that report are the service's rather than the framework's, and both
//! are ORDERS rather than words:
//!
//! * INSIDE one clause, an enumerated type's value set is listed from the front door's own
//!   table of the admissible values rather than from the type's declaration
//!   ([`service_value_set`]), so the order is computed from the values and belongs to the
//!   type — including the set NESTED inside the aggregate wrapper a collection member's
//!   clause states ([`service_element_set`]), which is read off the model and so would
//!   otherwise be listed in the element type's declaration order;
//! * ACROSS the clauses of one member, the expression that value had to match is stated
//!   before the bounds on it, the members themselves staying where the validating walk
//!   found them ([`in_pattern_first_order`]).
//!
//! ONE more is a WORD, and belongs to the shape rather than to the model text: the expression
//! a `@pattern` clause quotes is the one this service PUBLISHES for that shape
//! ([`PUBLISHED_PATTERNS`]), which for several of this model's shapes is not the `@pattern`
//! literal. Everything else in the clause — the envelope, the member path, the requirement's
//! wording and the value — stays the framework's, so neither the orders nor that expression
//! can reword a constraint.

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{envelope, Violation, ViolationKind};
use service_common::submitted_collections::declaring_member;
use service_common::validation::SubmittedEcho;
use service_common::validation_message::{
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations,
    element_constraint_set, element_set_requirement, hashed_enum_order, in_hashed_enum_order,
    in_pattern_first_order, quoting_the_submitted_collection, quoting_the_whole_submitted_value,
    requirement,
};
use smithy_server_runtime::{Refusal, Refused};
use std::collections::HashMap;

use super::served_operation::{
    ENUM_MEMBERS_STATED_BY, GRANULARITY_STATED_BY, PAGE_SIZE_STATED_BY, TIME_PERIOD_STATED_BY,
};
use crate::ops::get_dimension_values::{ADMISSIBLE_CONTEXTS, CONTEXT_REJECTION_MESSAGE};
use crate::ops::types::{
    ACCOUNT_SCOPE_VALUES, GRANULARITY_VALUES, GROUP_DEFINITION_TYPE_VALUES,
    LOOKBACK_PERIOD_IN_DAYS_VALUES, OFFERING_CLASS_VALUES, PAYMENT_OPTION_VALUES,
    SORT_ORDER_VALUES, TERM_IN_YEARS_VALUES,
};
use crate::state::{invalid_time_period_date, INVALID_QUERY_REFUSAL, SERVICE_ARN_PATTERN};

/// The error code every refusal worded here carries. The framework picks the same code for
/// a constraint refusal, so a row that only rewords the message keeps the code a client
/// branches on unchanged.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// What Cost Explorer answers a request that selects no cost and usage metrics.
///
/// Wholly FIXED text: it names neither the member nor the request, so every operation whose
/// metric list is required answers the same sentence for an absent one.
pub const MISSING_METRICS_REFUSAL: &str = "Selected metrics cannot be null";

/// The validation path of the metric-list member whose absence takes
/// [`MISSING_METRICS_REFUSAL`] (`Metrics`, lowerCamel as every path segment is).
const METRICS_PATH: &str = "metrics";

/// What Cost Explorer answers a request that names no time period.
///
/// Wholly FIXED text: it names the period in the service's own words rather than as a
/// member path, so every report whose period is required answers the same sentence for an
/// absent one.
pub const MISSING_TIME_PERIOD_REFUSAL: &str = "Time period is required";

/// The validation path of the time-period member whose absence takes
/// [`MISSING_TIME_PERIOD_REFUSAL`] (`TimePeriod`, lowerCamel as every path segment is).
const TIME_PERIOD_PATH: &str = "timePeriod";

/// What Cost Explorer answers a request whose time period is missing one of its two ends:
/// the member's role in the period (`Start` or `End`) and fixed text.
pub fn missing_time_period_end_refusal(role: &str) -> String {
    format!("{role} date is required")
}

/// `RecommendationsPageSize`'s modelled `@range` (`smithy_query(query="shape",
/// shape="RecommendationsPageSize")`), as the bounds a violation reports them in.
///
/// The recommendation requests' `PageSize` members target that shape, and the operation that
/// weighs its own page size states the WHOLE range, so the sentence needs both bounds while
/// a violation carries only the bound that failed.
const RECOMMENDATIONS_PAGE_SIZE_RANGE: (&str, &str) = ("0", "6000");

/// The validation path of the recommendation requests' `PageSize` member.
const PAGE_SIZE_PATH: &str = "pageSize";

/// What Cost Explorer answers a group definition whose `Type` is outside the modelled
/// `GroupDefinitionType` enum.
///
/// Wholly FIXED text: it names neither the rejected value, nor the group's position in the
/// request, nor the admissible types, so every rejected group type reads the same.
pub const GROUP_DEFINITION_TYPE_REFUSAL: &str = "Group Definition type is invalid.";

/// What Cost Explorer answers a sort definition whose `SortOrder` is outside the modelled
/// `SortOrder` enum.
///
/// Wholly FIXED text: it names neither the rejected value nor the definition's position in
/// the request, so every rejected order reads the same — which is also why the clause it
/// replaces cannot stand, the generic report naming a position inside the `SortBy` list.
/// The two values it lists are the whole modelled set (`smithy_query(query="shape",
/// shape="SortOrder")`), in the order the sentence states them.
pub const SORT_ORDER_REFUSAL: &str =
    "Metrics sorting order is not valid, valid value is ASCENDING or DESCENDING";

/// What Cost Explorer answers a resource tag key or value holding a character the tagging
/// surface does not admit.
///
/// Wholly FIXED text — no part of the request appears in it — and it spells out the same
/// character set the tag shapes' `@pattern` admits, which is why the pattern rather than a
/// member path is what selects it.
pub const TAG_CHARACTER_SET_REFUSAL: &str = "Tags can only contain letters, numbers, \
     spaces, and the following special characters: _ . : / = + - @";

/// The `@pattern` of `ResourceTagKey` and `ResourceTagValue` (`smithy_query(query="shape",
/// shape="ResourceTag")`).
///
/// Matched on instead of a member path so the sentence covers every member that targets a
/// tag shape — a tag key, a tag value, and an element of the key list `UntagResource`
/// takes — rather than one list's positions.
const RESOURCE_TAG_PATTERN: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$";

/// What Cost Explorer answers a resource tag KEY that carries no characters at all.
///
/// Wholly FIXED text: it names the member class and the one value it rejects, and carries no
/// part of the request.
pub const EMPTY_TAG_KEY_REFUSAL: &str = "ResourceTag key can't be an empty string";

/// The `@length` floor `ResourceTagKey` declares (`smithy_query(query="shape",
/// shape="ResourceTagKey")`: `@length(1, 128)`) — the one constraint an empty key breaks, and
/// the constraint [`EMPTY_TAG_KEY_REFUSAL`] is this service's words for.
const RESOURCE_TAG_KEY_MIN_LENGTH: i64 = 1;

/// The member whose empty key Cost Explorer answers with [`EMPTY_TAG_KEY_REFUSAL`]: the key
/// list the untagging surface takes, as the MODEL names it.
///
/// ONE member rather than every member targeting the tag-key shape: the key of a tag the
/// TAGGING surface carries keeps the front door's generic constraint report, which states the
/// floor at that member's own path. The floor alone cannot select the member either — other
/// shapes of this model declare a `@length` minimum of one — so the row is tied to BOTH the
/// member and the constraint, which is what stops the sentence from spreading to a
/// same-floored member of an unrelated shape.
const EMPTY_TAG_KEY_PATHS: &[&str] = &["resourceTagKeys"];

/// The `@pattern` of `YearMonthDay`, the shape both members of every `DateInterval` target
/// (`smithy_query(query="shape", shape="YearMonthDay")`).
const YEAR_MONTH_DAY_PATTERN: &str = r"^(\d{4}-\d{2}-\d{2})(T\d{2}:\d{2}:\d{2}Z)?$";

/// The expression Cost Explorer PUBLISHES for `YearMonthDay`: the declared one without the
/// `^`…`$` pair the model writes around it, which is the form its own refusals of a date
/// member quote — pinned here as text and checked against that derivation in this module's
/// own table test.
const PUBLISHED_YEAR_MONTH_DAY_PATTERN: &str = r"(\d{4}-\d{2}-\d{2})(T\d{2}:\d{2}:\d{2}Z)?";

/// The `@pattern` of `Arn`, the shape every member naming a resource of THIS service targets
/// — a cost category operation's `CostCategoryArn`, a tagging operation's `ResourceArn`
/// (`smithy_query(query="shape", shape="Arn")`, which also declares `@length(20, 2048)`).
const ARN_PATTERN: &str = r"^arn:aws[-a-z0-9]*:[a-z0-9]+:[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+$";

/// The `@pattern` of this model's FREE-TEXT shapes — `GenericString`, `TagKey` and the
/// `Value` a filter expression's `Values` list holds (`smithy_query(query="shape",
/// shape="Values")`, whose member declares it beside `@length(0, 1024)`).
///
/// The character class admits every character, so no value a caller can send breaks it: the
/// expression is only ever QUOTED, inside the constraint set a clause stated at a collection
/// member nests ([`service_element_set`]), and never reported as a broken constraint.
const FREE_TEXT_PATTERN: &str = r"^[\S\s]*$";

/// The expression Cost Explorer PUBLISHES for a free-text shape: the declared one without the
/// `^`…`$` pair the model writes around it, which is the form its own constraint sets quote.
const PUBLISHED_FREE_TEXT_PATTERN: &str = r"[\S\s]*";

/// The expression Cost Explorer PUBLISHES for `CostCategoryName` and `CostCategoryValue`, the
/// two shapes a cost category's own labels target: the declared class with `:` inside it,
/// which is the form its own refusals of a label quote.
///
/// The service admits a label holding a `:` and reports the class it ENFORCES, so the class it
/// publishes for those shapes holds that character beside the ones the model's own text names
/// — and because the clause and the check have to advertise ONE rule for the member, this is
/// also the text a label is held to (`super::unapplied_patterns`, which evaluates the
/// expression the boundary's own engine cannot compile).
pub(super) const PUBLISHED_COST_CATEGORY_LABEL_PATTERN: &str =
    r"^(?! )[\p{L}\p{N}\p{Z}-_:]*(?<! )$";

/// The expressions Cost Explorer PUBLISHES other than as the model writes them, each paired
/// with the model's own.
///
/// What a service publishes belongs to the SHAPE the value was checked against, so a row
/// holds for every member targeting that shape, in any operation and at any depth, and is
/// keyed by the model's expression rather than by a member path:
///
/// * the ARN of a resource of this service is published narrowed to this service's own
///   namespace and without the pair a whole-value expression is wrapped in — the same
///   expression a HANDLER's refusal of an ARN of another namespace quotes
///   (`crate::state::SERVICE_ARN_PATTERN`), so the two layers cannot advertise two different
///   rules for one member;
/// * the date a period is made of is published without that pair as well;
/// * so is the free-text class every unconstrained string of this model declares;
/// * a cost category's own label is published against the class the service ENFORCES, which
///   holds a character the checked-in shape's class does not name
///   ([`PUBLISHED_COST_CATEGORY_LABEL_PATTERN`]) — so a label refused anywhere in a request,
///   at a flat member of an operation's input or inside a filter expression at any depth,
///   cites the same class.
///
/// Every other expression of this model is published exactly as the model writes it, anchors
/// included — the timestamp `ZonedDateTime` and the recommendation detail id among them — so
/// this is a table of the four rather than a rule over anchors.
///
/// The CHECK runs the class the row publishes wherever the two differ in what they ADMIT
/// rather than only in their anchors (`super::unapplied_patterns` for the label class), so no
/// member is held to one rule and told another.
const PUBLISHED_PATTERNS: &[(&str, &str)] = &[
    (ARN_PATTERN, SERVICE_ARN_PATTERN),
    (YEAR_MONTH_DAY_PATTERN, PUBLISHED_YEAR_MONTH_DAY_PATTERN),
    (FREE_TEXT_PATTERN, PUBLISHED_FREE_TEXT_PATTERN),
    (
        super::unapplied_patterns::COST_CATEGORY_LABEL_PATTERN,
        PUBLISHED_COST_CATEGORY_LABEL_PATTERN,
    ),
];

/// How a clause of this service quotes a `@pattern` back: the expression Cost Explorer
/// publishes for the shape the value was checked against ([`PUBLISHED_PATTERNS`]), and the
/// model's own text for every shape that publishes no expression of its own.
fn quoted_pattern(declared: &str) -> String {
    PUBLISHED_PATTERNS
        .iter()
        .find(|(modelled, _)| *modelled == declared)
        .map_or_else(
            || declared.to_string(),
            |(_, published)| (*published).to_string(),
        )
}

/// The expressions of this model Cost Explorer publishes NO form of: the ones it answers in
/// its own words at EVERY member that carries them, naming the admissible characters or the
/// kind of value rather than quoting a regular expression.
///
/// Both are rows of [`service_sentence`] matched on the expression alone, with no member path
/// or operation narrowing them, so no refusal of this service ever quotes either expression —
/// which makes the requirement one the service does not state at all. A clause stating a
/// collection member's whole element constraint set therefore leaves it out
/// ([`service_element_set`]), because that set is read off the MODEL and so would otherwise
/// advertise a requirement this service never cites.
///
/// Every other expression is published, as the model writes it or in the form
/// [`PUBLISHED_PATTERNS`] gives it — including the date a period is made of, whose own sentence
/// is narrowed to the two members a period has, leaving every other date member quoting it.
const UNPUBLISHED_PATTERNS: &[&str] = &[RESOURCE_TAG_PATTERN, BILLING_VIEW_ARN_PATTERN];

/// Whether `declared` is an expression this service publishes no form of
/// ([`UNPUBLISHED_PATTERNS`]).
fn unpublished(declared: &str) -> bool {
    UNPUBLISHED_PATTERNS.contains(&declared)
}

/// `violation` with its `@pattern` requirement quoting the expression this service publishes
/// for that shape ([`quoted_pattern`]); every other violation unchanged.
///
/// The member path, the echoed value and the requirement's wording stay the framework's: only
/// the expression inside the clause is the service's.
fn quoting_the_published_pattern(violation: &Violation) -> Violation {
    let ViolationKind::Pattern(declared) = &violation.kind else {
        return violation.clone();
    };
    Violation {
        path: violation.path.clone(),
        kind: ViolationKind::Pattern(quoted_pattern(declared)),
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    }
}

/// What Cost Explorer answers a `BillingViewArn` that is not an ARN of the billing view
/// kind.
///
/// Wholly FIXED text: it states what kind of ARN the member takes and carries neither the
/// rejected ARN nor the pattern it failed.
pub const BILLING_VIEW_ARN_REFUSAL: &str = "Billing View Arn type not supported or invalid.";

/// The `@pattern` of `BillingViewArn` (`smithy_query(query="shape",
/// shape="BillingViewArn")`), which is what makes an ARN one of the billing view kind.
///
/// Matched on instead of a member path so every report that scopes itself to a billing view
/// answers alike. The shape's `@length` is a separate constraint and keeps the framework's
/// report: this sentence is about the KIND of ARN.
const BILLING_VIEW_ARN_PATTERN: &str =
    r"^arn:aws[a-z-]*:(billing)::[0-9]{12}:billingview/[-a-zA-Z0-9/:_+=.-@]{1,43}$";

/// What Cost Explorer answers a cost and usage report whose granularity it does not
/// support.
///
/// Wholly FIXED text: it names neither the rejected value nor a member path, and it spells
/// the admissible periods out in the service's own words rather than as a value set, so
/// every rejected granularity reads the same. WHICH operations state it is
/// [`GRANULARITY_STATED_BY`]'s, asked by whoever knows the operation ([`request_refusal`]);
/// every other report whose granularity is refused keeps the front door's generic constraint
/// report.
pub const GRANULARITY_REFUSAL: &str = "Granularity can only be MONTHLY, DAILY or HOURLY";

/// The validation path of the granularity member whose refusal takes
/// [`GRANULARITY_REFUSAL`] (`Granularity`, lowerCamel as every path segment is).
const GRANULARITY_PATH: &str = "granularity";

/// The enum shapes whose refusal an operation that weighs its own members words as "Invalid
/// <Member>. Supported value(s): …" — the recommendation purchase request's own enum members
/// (`smithy_query(query="shape", shape="GetReservationPurchaseRecommendationRequest")`:
/// `AccountScope`, `LookbackPeriodInDays`, `TermInYears`, `PaymentOption`, and the
/// `OfferingClass` of its `ServiceSpecification`).
///
/// Each row is the modelled value set of one such shape, matched as a SET so a row is tied
/// to the shape rather than to a member name; the sentence itself is built from the member's
/// own name and the value set the member was checked against. WHICH operations state it is
/// [`ENUM_MEMBERS_STATED_BY`]'s, asked by whoever knows the operation ([`request_refusal`]);
/// every other enum of the model keeps the front door's generic constraint report.
const SERVICE_LISTED_ENUMS: &[&[&str]] = &[
    ACCOUNT_SCOPE_VALUES,
    LOOKBACK_PERIOD_IN_DAYS_VALUES,
    TERM_IN_YEARS_VALUES,
    PAYMENT_OPTION_VALUES,
    OFFERING_CLASS_VALUES,
];

/// How this service words the refusal the framework described as `violations`, or `None` to
/// keep the framework's own wording.
///
/// A member the service words itself answers that sentence alone; otherwise the front door's
/// generic report serves, with each enum's value set listed in the order this service lists
/// that enum ([`service_value_set`]) and the clauses of one member in the order this service
/// states them ([`in_pattern_first_order`]: the expression a value had to match before the
/// bounds on it, the members themselves left where the validating walk found them).
pub fn service_refusal(violations: &[Violation]) -> Option<Refused> {
    if let Some(message) = violations.iter().find_map(service_sentence) {
        return Some(refused(message));
    }
    let restated = in_this_services_order(violations);
    if restated.as_slice() == violations {
        // Nothing to restate and nothing to reorder: the framework's own report is what the
        // service answers.
        return None;
    }
    envelope(&restated).map(refused)
}

/// `violations` as this service states them: each enum's value set in the order this service
/// lists that enum, each `@pattern` requirement quoting the expression this service publishes
/// for that shape, and the clauses of one member with the expression its value had to match
/// before the bounds on it.
///
/// The ONE place all three are applied, so a refusal that reaches the centralized walk and
/// one worded with the request in hand ([`request_refusal`]) cannot state the same clauses
/// in two different orders or quote one shape's expression two ways.
fn in_this_services_order(violations: &[Violation]) -> Vec<Violation> {
    in_pattern_first_order(violations)
        .into_iter()
        .map(service_value_set)
        .map(|violation| quoting_the_published_pattern(&violation))
        .collect()
}

/// The caller-visible answer for a message this service chose.
fn refused(message: String) -> Refused {
    Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message,
    }
}

/// The sentence Cost Explorer words `violation` with itself, or `None` when the member keeps
/// the front door's generic constraint report.
///
/// ONE ROW PER MEMBER (or per constraint, where the rule belongs to the shape rather than
/// to a position in one request). Every row is tied to the model — to the constraint the
/// value was checked against, not just to a name — so a same-named member of an unrelated
/// shape added later does not silently inherit a sentence written for this one. Two rows are
/// an operation's rather than a member's or a shape's, and WHICH operations state them is
/// `super::served_operation`'s, asked by whoever knows the operation ([`request_refusal`]).
fn service_sentence(violation: &Violation) -> Option<String> {
    let path = violation.path.as_str();
    match &violation.kind {
        // `GetDimensionValuesRequest$Context`: the operation admits only a proper subset of
        // the `Context` enum it targets, so the generic report would advertise a value the
        // operation refuses. A value in the enum but outside the operation's set never
        // reaches here (the shape accepts it); the handler refuses that one with the SAME
        // sentence.
        ViolationKind::EnumValue(checked)
            if path == CONTEXT_PATH && narrows(&ADMISSIBLE_CONTEXTS, checked) =>
        {
            Some(CONTEXT_REJECTION_MESSAGE.to_string())
        }
        // The enum members an operation of its own weighs: it names the member and lists
        // the values it supports, in the order the value set arrives in. WHICH operations
        // state it is [`ENUM_MEMBERS_STATED_BY`]'s, asked by whoever knows the operation
        // ([`request_refusal`]); a caller that does not know it keeps this sentence, which
        // is what the member alone can say.
        ViolationKind::EnumValue(checked) if service_listed_enum(violation) => {
            Some(unsupported_value_refusal(path, checked))
        }
        // A group definition's `Type`, wherever in a request's `GroupBy` list it sits.
        ViolationKind::EnumValue(checked) if same_values(GROUP_DEFINITION_TYPE_VALUES, checked) => {
            Some(GROUP_DEFINITION_TYPE_REFUSAL.to_string())
        }
        // A sort definition's `SortOrder`, wherever in a request's `SortBy` it sits — the
        // member is a QUERY member, weighed by the service's own query validation rather
        // than reported as a modelled enum, so neither the element position the generic
        // clause names nor the value it echoes is part of what the service answers.
        ViolationKind::EnumValue(checked) if same_values(SORT_ORDER_VALUES, checked) => {
            Some(SORT_ORDER_REFUSAL.to_string())
        }
        // The metric list every cost and usage report selects its figures with.
        ViolationKind::MissingRequiredMember if path == METRICS_PATH => {
            Some(MISSING_METRICS_REFUSAL.to_string())
        }
        // The period every report is asked over, and either of its two ends, for an operation
        // that words that period itself. WHICH operations state these is
        // [`TIME_PERIOD_STATED_BY`]'s, asked by whoever knows the operation
        // ([`request_refusal`]); a caller that does not know it keeps these sentences, which
        // are what the member alone can say.
        ViolationKind::MissingRequiredMember if path == TIME_PERIOD_PATH => {
            Some(MISSING_TIME_PERIOD_REFUSAL.to_string())
        }
        ViolationKind::MissingRequiredMember => {
            time_period_role(path).map(missing_time_period_end_refusal)
        }
        // A recommendation request's page size outside the range it publishes: the operation
        // that weighs its own page size states the whole range, whichever of the two bounds
        // the value fell outside. WHICH operations state it is [`PAGE_SIZE_STATED_BY`]'s,
        // asked by whoever knows the operation ([`request_refusal`]); a caller that does not
        // know it keeps this sentence, which is what the member alone can say.
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
            if recommendations_page_size(violation) =>
        {
            Some(format!(
                "{} should be between {} and {} inclusive",
                modelled_member_name(path),
                RECOMMENDATIONS_PAGE_SIZE_RANGE.0,
                RECOMMENDATIONS_PAGE_SIZE_RANGE.1
            ))
        }
        // A value a FILTER matches on, outside the bound the shape behind it declares. A
        // filter is a QUERY rather than a resource this account holds, and Cost Explorer
        // weighs a query with its own validation: it answers that the query is invalid
        // instead of stating the clause the model declares for the value, which is the same
        // sentence it answers a search term it will not search for
        // (`crate::state::validate_search_string`). Only the MEASURE of a value is answered
        // this way — which metadata type a selector names is reported as the out-of-set
        // value it is, and the same expression STORED as part of a resource (a monitor's
        // specification, a subscription's threshold, a cost category's rule) keeps the
        // constraint report, which is what each of those is recorded answering.
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
            if names_a_filter_value(path) =>
        {
            Some(INVALID_QUERY_REFUSAL.to_string())
        }
        // A tag key, a tag value, or an element of a tag-key list: the service explains
        // which characters a tag may hold instead of quoting the pattern.
        ViolationKind::Pattern(pattern) if pattern == RESOURCE_TAG_PATTERN => {
            Some(TAG_CHARACTER_SET_REFUSAL.to_string())
        }
        // A tag KEY with no characters at all: the service says a key cannot be empty
        // instead of stating the `@length` floor that makes it so.
        ViolationKind::MinLength(RESOURCE_TAG_KEY_MIN_LENGTH) if names_a_resource_tag_key(path) => {
            Some(EMPTY_TAG_KEY_REFUSAL.to_string())
        }
        // Either member of a request's time period, for an operation that words the date
        // rule itself: the service names the member's role in the period and the date format
        // it accepts (see [`TIME_PERIOD_STATED_BY`], above).
        ViolationKind::Pattern(pattern) if pattern == YEAR_MONTH_DAY_PATTERN => {
            time_period_role(path).map(invalid_time_period_date)
        }
        // The billing view a report scopes itself to.
        ViolationKind::Pattern(pattern) if pattern == BILLING_VIEW_ARN_PATTERN => {
            Some(BILLING_VIEW_ARN_REFUSAL.to_string())
        }
        // Every other refusal keeps the framework's generic constraint report.
        _ => None,
    }
}

/// The validation path of `GetDimensionValuesRequest$Context`.
const CONTEXT_PATH: &str = "context";

/// The input member a cost and usage QUERY carries its filter expression in, as a validation
/// path spells it (`Filter`, lowerCamel as every path segment is).
const FILTER_PATH: &str = "filter";

/// The member of a filter selector holding the values it matches on (`Values` of
/// `DimensionValues`, `TagValues`, `CostCategoryValues` and `ProductAttributeValues` — the
/// one member all four declare beside their key and match options,
/// `smithy_query(query="shape", shape="Expression")`).
const SELECTOR_VALUES_PATH: &str = "values";

/// Whether `path` names the values a selector of a request's own FILTER matches on.
///
/// Read off the path rather than listed per operation for two reasons: an `Expression` nests
/// through any number of `And`, `Or` and `Not` steps, so no finite list covers the positions
/// a selector arrives at; and what decides the sentence is the member the expression arrived
/// in — a `Filter` is a query, while the same expression reached through a monitor's
/// specification, a subscription's threshold or a cost category's rule is part of a resource
/// this account holds. The steps a validating walk takes THROUGH a list are dropped first
/// ([`modelled_path`]), so an element's own position is no part of the reading.
fn names_a_filter_value(path: &str) -> bool {
    let named = modelled_path(path);
    let mut segments = named.split('.');
    segments.next() == Some(FILTER_PATH) && named.rsplit('.').next() == Some(SELECTOR_VALUES_PATH)
}

/// Whether `path` names the key list whose empty element Cost Explorer words itself
/// ([`EMPTY_TAG_KEY_PATHS`]).
///
/// The member is reached THROUGH a list, so the steps the validating walk takes through one
/// are dropped before the member is read ([`modelled_path`]): a key is the same member of the
/// same shape whichever position of the list carried it.
fn names_a_resource_tag_key(path: &str) -> bool {
    let named = modelled_path(path);
    EMPTY_TAG_KEY_PATHS.contains(&named.as_str())
}

/// The step a validating walk takes through a collection, after the position or key it
/// reached (`aws_smithy_schema_server::constraints::path`).
const COLLECTION_STEP: &str = "member";

/// `path` with the steps a validating walk takes THROUGH a list removed — a 1-based position
/// and the [`COLLECTION_STEP`] after it — so a member is named as the MODEL declares it
/// however deep in a list it sat.
///
/// Only a position written in digits is dropped, and only together with the step that follows
/// it, so a map entry whose KEY a caller wrote in digits is the one path this reading cannot
/// tell from a position — and this model declares no map, so no such path exists.
fn modelled_path(path: &str) -> String {
    let mut named: Vec<&str> = Vec::new();
    let mut segments = path.split('.').peekable();
    while let Some(segment) = segments.next() {
        let is_position = !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit());
        if is_position && segments.peek() == Some(&COLLECTION_STEP) {
            segments.next();
            continue;
        }
        named.push(segment);
    }
    named.join(".")
}

/// Whether `violation` is a granularity outside the set the `Granularity` enum declares —
/// the third refusal whose sentence follows the OPERATION the request named rather than the
/// member it is about (see `super::served_operation`'s [`GRANULARITY_STATED_BY`]).
fn unsupported_granularity(violation: &Violation) -> bool {
    violation.path == GRANULARITY_PATH
        && matches!(
            &violation.kind,
            ViolationKind::EnumValue(checked) if same_values(GRANULARITY_VALUES, checked)
        )
}

/// Whether `violation` is one of the three a request's TIME PERIOD earns a sentence of this
/// service's for — the whole period absent, one of its two ends absent, or an end that is not
/// a date — the fourth family of refusals whose sentence follows the OPERATION the request
/// named rather than the member it is about (see `super::served_operation`'s
/// [`TIME_PERIOD_STATED_BY`]).
fn words_the_time_period(violation: &Violation) -> bool {
    match &violation.kind {
        ViolationKind::MissingRequiredMember => {
            violation.path == TIME_PERIOD_PATH || time_period_role(&violation.path).is_some()
        }
        ViolationKind::Pattern(pattern) => {
            pattern == YEAR_MONTH_DAY_PATTERN && time_period_role(&violation.path).is_some()
        }
        _ => false,
    }
}

/// Whether `violation` is a `PageSize` outside the range `RecommendationsPageSize` declares
/// — one of the two refusals whose sentence follows the OPERATION the request named rather
/// than the member it is about (see `super::served_operation`'s [`PAGE_SIZE_STATED_BY`]).
fn recommendations_page_size(violation: &Violation) -> bool {
    if violation.path != PAGE_SIZE_PATH {
        return false;
    }
    match &violation.kind {
        ViolationKind::MinValue(bound) | ViolationKind::MaxValue(bound) => {
            bound == RECOMMENDATIONS_PAGE_SIZE_RANGE.0 || bound == RECOMMENDATIONS_PAGE_SIZE_RANGE.1
        }
        _ => false,
    }
}

/// Whether `violation` is a value outside one of the enum shapes an operation of its own
/// lists the supported values of ([`SERVICE_LISTED_ENUMS`]) — the other refusal whose
/// sentence follows the operation (`super::served_operation`'s [`ENUM_MEMBERS_STATED_BY`]).
fn service_listed_enum(violation: &Violation) -> bool {
    let ViolationKind::EnumValue(checked) = &violation.kind else {
        return false;
    };
    SERVICE_LISTED_ENUMS
        .iter()
        .any(|modelled| same_values(modelled, checked))
}

/// `violation` with an enumerated type's value set stated in the order the SERVICE lists
/// that type's values; unchanged for every other violation.
///
/// The front door holds the values a member admits in a table keyed on each value's own
/// text and lists them by walking that table — ascending bucket, a bucket holding two
/// values read from the head each was pushed onto — rather than by walking the type's
/// declaration. So the order belongs to the enumerated TYPE and is computed from its values:
/// every member targeting one type, in any operation and at any depth, is stated alike, and
/// a type the model gains needs no row here. The derivation is the fleet's one home for it
/// ([`in_hashed_enum_order`]), shared with every other service whose refusals list a value
/// set that way, and it only re-orders what goes into the clause — the member path, the
/// echoed value and the requirement's wording stay the framework's.
fn service_value_set(violation: &Violation) -> Violation {
    in_hashed_enum_order(violation)
}

/// The structures this model NESTS below an operation's own members that declare a collection
/// member of their own.
///
/// A member schema carries its own target shape's TYPE and not the members of the shape it
/// targets (`aws_smithy_schema::Schema::member_name`), so a collection reached BELOW an
/// input's own members — a filter expression's `MatchOptions` or `Values`, reported at
/// `<member>.…​.matchOptions` — is not reachable from the operation's input shape at all and is
/// read off the declaring structure's own schema instead ([`nested_element_set`]).
///
/// One entry per structure of this model that declares a collection member, read off the model
/// rather than off the operations whose refusals a recording covers: the rule is the service's
/// and not one operation's, and a member path no shape here declares a collection of
/// constrained scalars at keeps the framework's own clause. The lookup is by the member's LAST
/// step (`declaring_member`), which is what makes the agreement [`element_constraint_set`]
/// requires the thing that decides it: two of these shapes declaring one name with DIFFERENT
/// element constraints answer `None` rather than a guessed set.
const NESTED_COLLECTION_SHAPES: &[&Schema] = &[
    crate::ops::types::ANOMALY_SUBSCRIPTION_SCHEMA,
    crate::ops::types::COST_CATEGORY_SPLIT_CHARGE_RULE_SCHEMA,
    crate::ops::types::COST_CATEGORY_SPLIT_CHARGE_RULE_PARAMETER_SCHEMA,
    crate::ops::types::COST_CATEGORY_VALUES_SCHEMA,
    crate::ops::types::DIMENSION_VALUES_SCHEMA,
    crate::ops::types::PRODUCT_ATTRIBUTE_VALUES_SCHEMA,
    crate::ops::types::SAVINGS_PLANS_PURCHASE_ANALYSIS_CONFIGURATION_SCHEMA,
    crate::ops::types::TAG_VALUES_SCHEMA,
];

/// The requirement a clause states at the collection member `collection` of the operation
/// whose input shape is `input_schema`, for a constraint one of that collection's ELEMENTS
/// broke — or `None` when that member's element shape declares no constraint set this service
/// states, which keeps the clause the framework renders.
///
/// The set itself and the wrapper around it are the shared ones
/// ([`element_constraint_set`] reads the element shape's WHOLE declared set off the model,
/// because a refusal carries only the constraints that failed, and
/// [`element_set_requirement`] nests it), and each requirement is worded by the framework
/// ([`requirement`]). Only the two renderings that are this service's own are applied inside
/// it, the SAME two [`in_this_services_order`] applies to a clause stated at a reported
/// member — an enumerated type's value set listed in the order the front door walks its table
/// of the admissible values, and a `@pattern` quoting the expression this service publishes
/// ([`quoted_pattern`]) — so one enumerated type is listed alike whether the member that
/// carried it is a scalar or an element of a collection. The listing order is the fleet's one
/// derivation of it over the values themselves ([`hashed_enum_order`], which is what
/// [`in_hashed_enum_order`] states a reported set with), so the two cannot drift apart.
///
/// Two things about WHICH constraints the set holds are this service's:
///
/// * a collection the operation's input shape does not declare itself is looked up in the
///   structure that DOES declare it ([`nested_element_set`]), so the depth a collection sits
///   at does not decide whether its elements are grouped;
/// * an expression this service PUBLISHES NO FORM OF ([`UNPUBLISHED_PATTERNS`]) is left out,
///   because a clause can only state an expression the service quotes. The set left with no
///   requirement at all keeps the framework's clause, the fail-safe direction.
fn service_element_set(input_schema: &'static Schema, collection: &str) -> Option<String> {
    let declared = element_constraint_set(&[input_schema], collection)
        .or_else(|| nested_element_set(collection))?;
    let stated: Vec<String> = declared
        .into_iter()
        .filter(|declared| !matches!(declared, ViolationKind::Pattern(p) if unpublished(p)))
        .map(|declared| match declared {
            // The CHECK ran the model's expression as written; only how it is quoted back is
            // this service's.
            ViolationKind::Pattern(pattern) => {
                requirement(ViolationKind::Pattern(quoted_pattern(&pattern)))
            }
            ViolationKind::EnumValue(values) => requirement(ViolationKind::EnumValue(
                hashed_enum_order(&values)
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
            )),
            other => requirement(other),
        })
        .collect();
    (!stated.is_empty()).then(|| element_set_requirement(&stated))
}

/// The constraint set the ELEMENT shape of a collection NESTED below an operation's own
/// members declares, read off the structure that declares that collection
/// ([`NESTED_COLLECTION_SHAPES`]).
///
/// The member is looked up by the LAST step of its path, the name the declaring structure
/// knows it by (`declaring_member`, the fleet's one spelling of that step), since a nested
/// member is declared by the structure holding it rather than by the operation's input.
fn nested_element_set(collection: &str) -> Option<Vec<ViolationKind>> {
    element_constraint_set(NESTED_COLLECTION_SHAPES, declaring_member(collection))
}

/// The sentence that names a member and the values it supports, built from the member's
/// modelled name and the value set the member was checked against — so neither the list nor
/// the name is written out here.
fn unsupported_value_refusal(path: &str, checked: &[String]) -> String {
    format!(
        "Invalid {}. Supported value(s): {}",
        modelled_member_name(path),
        checked.join(", ")
    )
}

/// The member name as the MODEL spells it, recovered from its validation path: a path
/// segment is the member name in lowerCamel, and the service's own sentences name the
/// member as the API documents it.
fn modelled_member_name(path: &str) -> String {
    let segment = path.split('.').next_back().unwrap_or(path);
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// The role a time-period member plays in the period it belongs to, as the service names it
/// in a refusal.
///
/// `None` for any other member that targets the same date shape, which keeps the sentence
/// to the two members a period is made of.
fn time_period_role(path: &str) -> Option<&'static str> {
    match path.split('.').next_back()? {
        "start" => Some("Start"),
        "end" => Some("End"),
        _ => None,
    }
}

/// Whether `admissible` is a PROPER subset of the `checked` value set the boundary
/// validator reported — i.e. whether the member really is one whose operation narrows the
/// enum shape it was validated against.
fn narrows(admissible: &[&str], checked: &[String]) -> bool {
    checked.len() > admissible.len()
        && admissible
            .iter()
            .all(|value| checked.iter().any(|checked| checked == value))
}

/// Whether the `checked` value set the boundary validator reported is exactly `expected`,
/// as a SET: the validator reports a shape's values in the model's order, which need be
/// neither the order the generated value list carries them in nor the order the service
/// states them in.
fn same_values(expected: &[&str], checked: &[String]) -> bool {
    checked.len() == expected.len()
        && expected
            .iter()
            .all(|value| checked.iter().any(|checked| checked == value))
}

/// How this service words the refusal of a request whose OWN VALUES are in hand: the
/// sentence [`service_refusal`] states, plus the two parts of the report that no violation
/// carries and only the request can answer.
///
/// `echoed` is each violation paired with how a clause can state the value it is about, and
/// `lists` is every list of scalars the request carried, keyed by the member path the
/// boundary walk reports that list at; both come from the one shared collecting walk
/// (`service_common::validation`), which owns every bound on what a clause may quote.
/// `input_schema` is the operation's own input shape, which the element constraint sets are
/// read off — the refusal carries only the constraints that FAILED, so a set read off the
/// violations would be missing the ones the value satisfied.
///
/// Two differences from the report the framework renders, both about a member whose type is
/// a COLLECTION:
///
/// * a constraint broken by one of a list's ELEMENTS is stated ONCE at the list member —
///   no element position and no `member` step — with the whole set the element shape
///   declares nested inside the aggregate wrapper, so two broken constraints of one
///   element, and two offending elements, are one validation error about one member. That
///   nested set is listed as this service lists one ([`service_element_set`]), which is the
///   only part of it that is not read straight off the model;
/// * the value such a clause states, and the value a clause about the list's OWN `@length`
///   states, is the list the caller submitted, rendered the way a list renders — the
///   boundary walk has no rendering for a collection and summarises it as its element
///   count, which is not a value any caller sent.
///
/// `operation` is the operation the request named, which this path knows and
/// [`service_refusal`] does not: it decides the four sentences that follow the operation
/// rather than the member (`super::served_operation`'s [`PAGE_SIZE_STATED_BY`],
/// [`ENUM_MEMBERS_STATED_BY`], [`GRANULARITY_STATED_BY`] and [`TIME_PERIOD_STATED_BY`]).
///
/// Every other clause, the member paths, the requirements and the envelope stay the
/// framework's, the clauses are stated in this service's own order
/// ([`in_this_services_order`]'s two halves) quoting the expressions it publishes
/// ([`quoted_pattern`]), and a member this service words itself still answers that sentence
/// alone. `None` when the request breaks no modelled constraint.
pub fn request_refusal(
    echoed: Vec<(Violation, SubmittedEcho)>,
    lists: &HashMap<String, String>,
    input_schema: &'static Schema,
    operation: &str,
) -> Option<Refused> {
    if echoed.is_empty() {
        return None;
    }
    let sentence = echoed.iter().find_map(|(violation, _)| {
        // The four sentences an operation of its own states belong to the operations that
        // state them; for every other operation those members' refusals are the framework's
        // own report.
        if recommendations_page_size(violation) && !PAGE_SIZE_STATED_BY.contains(&operation) {
            return None;
        }
        if service_listed_enum(violation) && !ENUM_MEMBERS_STATED_BY.contains(&operation) {
            return None;
        }
        if words_the_time_period(violation) && !TIME_PERIOD_STATED_BY.contains(&operation) {
            return None;
        }
        if unsupported_granularity(violation) {
            return GRANULARITY_STATED_BY
                .contains(&operation)
                .then(|| GRANULARITY_REFUSAL.to_string());
        }
        service_sentence(violation)
    });
    if let Some(message) = sentence {
        return Some(refused(message));
    }
    // Asked AFTER the sentences above, which an operation states over the values the member
    // admits as the MODEL declares them: the order below is the front door's own listing of
    // that set, and the two layers do not share it.
    let stated: Vec<Violation> = echoed
        .into_iter()
        .map(|(violation, echo)| {
            // The whole value first, then the collection: the two restore DISJOINT clauses
            // — one whose value half the framework elided, and one whose value half is the
            // framework's own summary of a collection's size — so neither can undo the other.
            let stated = quoting_the_whole_submitted_value(service_value_set(&violation), &echo);
            quoting_the_submitted_collection(stated, echo)
        })
        .collect();
    aws_validation_refusal_over_elements_stating_quoting_withholding_violations(
        // The clauses in the order this service states them, which is the same order
        // [`service_refusal`] states them in.
        &Refusal::Invalid(in_pattern_first_order(&stated).into_iter().cloned().collect()),
        &[input_schema],
        // A `@pattern` requirement quotes the expression Cost Explorer PUBLISHES for that
        // shape ([`quoted_pattern`]), which for most of them is the model's own text — the
        // same rendering [`service_refusal`] applies, asked here so an element shape's
        // constraint set is quoted alike.
        quoted_pattern,
        |collection| lists.get(collection).cloned(),
        // Nothing is withheld: no member of this model is `@sensitive`, so every clause
        // states the value the request carried.
        |_| false,
        // The set nested inside a collection member's clause, stated so an enumerated
        // element type is listed the way this service lists that type
        // ([`service_element_set`]) rather than in the order the model declares it.
        |collection| service_element_set(input_schema, collection),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value set the boundary validator reports for the `Context` enum shape
    /// (`smithy_query(query="shape", shape="Context")`).
    fn context_enum() -> Vec<String> {
        owned(&["COST_AND_USAGE", "RESERVATIONS", "SAVINGS_PLANS"])
    }

    /// The value set the boundary validator reports for the `Granularity` enum shape, in
    /// the model's own order (`smithy_query(query="shape", shape="Granularity")`) — which
    /// is neither the order the generated value list carries nor the order the service
    /// states.
    fn granularity_enum() -> Vec<String> {
        owned(&["DAILY", "MONTHLY", "HOURLY"])
    }

    /// The value set the boundary validator reports for the `LookbackPeriodInDays` enum
    /// shape, in the model's own order (`smithy_query(query="shape",
    /// shape="LookbackPeriodInDays")`).
    fn lookback_period_enum() -> Vec<String> {
        owned(&["SEVEN_DAYS", "THIRTY_DAYS", "SIXTY_DAYS"])
    }

    /// The value set the boundary validator reports for the `TermInYears` enum shape, in
    /// the model's own order (`smithy_query(query="shape", shape="TermInYears")`).
    fn term_in_years_enum() -> Vec<String> {
        owned(&["ONE_YEAR", "THREE_YEARS"])
    }

    /// The value set the boundary validator reports for the `GroupDefinitionType` enum
    /// shape, in the model's own order (`smithy_query(query="shape",
    /// shape="GroupDefinitionType")`).
    fn group_definition_type_enum() -> Vec<String> {
        owned(&["DIMENSION", "TAG", "COST_CATEGORY", "PRODUCT_ATTRIBUTE"])
    }

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        }
    }

    fn absent(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        }
    }

    /// RULE: a member Cost Explorer words itself through a sentence belonging to the SHAPE
    /// the value broke is answered with that sentence — which carries no constraint
    /// vocabulary and no member path — whichever operation was addressed.
    ///
    /// The table spans every such member: a narrowed enum, a group definition's type, an
    /// absent required list, the tag character set (reached through a key, a value and a list
    /// element, which is what proves the row is tied to the shape rather than to one
    /// position), and each member of a time period (through the period of an operation the
    /// issue did not cite as well).
    #[test]
    fn a_member_the_service_words_itself_takes_its_own_sentence() {
        let cases = [
            (
                "a context narrowed by its operation",
                violation("context", ViolationKind::EnumValue(context_enum())),
                CONTEXT_REJECTION_MESSAGE.to_string(),
            ),
            (
                "a group definition type outside the enum",
                violation(
                    "groupBy.1.member.type",
                    ViolationKind::EnumValue(group_definition_type_enum()),
                ),
                GROUP_DEFINITION_TYPE_REFUSAL.to_string(),
            ),
            (
                "an absent metric list",
                absent("metrics"),
                MISSING_METRICS_REFUSAL.to_string(),
            ),
            (
                "an absent time period",
                absent("timePeriod"),
                MISSING_TIME_PERIOD_REFUSAL.to_string(),
            ),
            (
                "a time period missing its start",
                absent("timePeriod.start"),
                missing_time_period_end_refusal("Start"),
            ),
            (
                "a time period missing its end",
                absent("timePeriod.end"),
                missing_time_period_end_refusal("End"),
            ),
            (
                "a billing view ARN that is not one",
                violation(
                    "billingViewArn",
                    ViolationKind::Pattern(BILLING_VIEW_ARN_PATTERN.to_string()),
                ),
                BILLING_VIEW_ARN_REFUSAL.to_string(),
            ),
            (
                "a tag key outside the admissible character set",
                violation(
                    "resourceTagKeys.1.member",
                    ViolationKind::Pattern(RESOURCE_TAG_PATTERN.to_string()),
                ),
                TAG_CHARACTER_SET_REFUSAL.to_string(),
            ),
            (
                "a tag key of a tag pair",
                violation(
                    "resourceTags.3.key",
                    ViolationKind::Pattern(RESOURCE_TAG_PATTERN.to_string()),
                ),
                TAG_CHARACTER_SET_REFUSAL.to_string(),
            ),
            (
                "a tag value of a tag pair",
                violation(
                    "resourceTags.3.value",
                    ViolationKind::Pattern(RESOURCE_TAG_PATTERN.to_string()),
                ),
                TAG_CHARACTER_SET_REFUSAL.to_string(),
            ),
            (
                "a time period's start",
                violation(
                    "timePeriod.start",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
                invalid_time_period_date("Start"),
            ),
            (
                "a time period's end",
                violation(
                    "timePeriod.end",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
                invalid_time_period_date("End"),
            ),
            (
                "the start of a baseline period",
                violation(
                    "baselineTimePeriod.start",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
                invalid_time_period_date("Start"),
            ),
        ];

        for (label, violation, expected) in cases {
            let refused = service_refusal(std::slice::from_ref(&violation))
                .unwrap_or_else(|| panic!("case {label:?}: expected the service's own sentence"));
            assert_eq!(
                (refused.code.as_str(), refused.message.as_str()),
                (VALIDATION_EXCEPTION, expected.as_str()),
                "case {label:?}: got {refused:?}"
            );
            assert!(
                !refused.message.contains("failed to satisfy constraint")
                    && !refused.message.contains("validation error")
                    && violation
                        .value
                        .as_deref()
                        .is_none_or(|sent| !refused.message.contains(sent)),
                "case {label:?}: a service sentence is neither the constraint report nor an \
                 echo of the rejected value, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a sentence that follows the OPERATION (`super::served_operation`) is what the
    /// member alone can say where the operation is not known — a refusal reaching the
    /// centralized walk with the violations alone.
    ///
    /// The table spans the members an operation of its own weighs: four of its enum members,
    /// one of them nested inside a structure, and both ends of its page-size range. WHICH
    /// operations state them is exercised end to end, where the operation is known.
    #[test]
    fn a_sentence_the_operation_decides_is_what_the_member_alone_can_say() {
        let cases = [
            (
                "a lookback period outside the enum",
                violation(
                    "lookbackPeriodInDays",
                    ViolationKind::EnumValue(lookback_period_enum()),
                ),
                "Invalid LookbackPeriodInDays. Supported value(s): SEVEN_DAYS, THIRTY_DAYS, \
                 SIXTY_DAYS"
                    .to_string(),
            ),
            (
                "a term in years outside the enum",
                violation("termInYears", ViolationKind::EnumValue(term_in_years_enum())),
                "Invalid TermInYears. Supported value(s): ONE_YEAR, THREE_YEARS".to_string(),
            ),
            (
                "an account scope outside the enum",
                violation(
                    "accountScope",
                    ViolationKind::EnumValue(owned(ACCOUNT_SCOPE_VALUES)),
                ),
                format!(
                    "Invalid AccountScope. Supported value(s): {}",
                    ACCOUNT_SCOPE_VALUES.join(", ")
                ),
            ),
            (
                "an offering class outside the enum, nested in a service specification",
                violation(
                    "serviceSpecification.offeringClass",
                    ViolationKind::EnumValue(owned(OFFERING_CLASS_VALUES)),
                ),
                format!(
                    "Invalid OfferingClass. Supported value(s): {}",
                    OFFERING_CLASS_VALUES.join(", ")
                ),
            ),
            (
                "a page size outside the published range",
                violation("pageSize", ViolationKind::MaxValue("6000".to_string())),
                "PageSize should be between 0 and 6000 inclusive".to_string(),
            ),
            (
                "a page size under the published range",
                violation("pageSize", ViolationKind::MinValue("0".to_string())),
                "PageSize should be between 0 and 6000 inclusive".to_string(),
            ),
        ];

        for (label, violation, own) in cases {
            let refused = service_refusal(std::slice::from_ref(&violation))
                .unwrap_or_else(|| panic!("case {label:?}: expected the member's own sentence"));
            assert_eq!(
                (refused.code.as_str(), refused.message.as_str()),
                (VALIDATION_EXCEPTION, own.as_str()),
                "case {label:?}: got {refused:?}"
            );
        }
    }

    /// One row per enumerated type a refusal of this service is seen listing: the type, the
    /// values in the order the MODEL declares them (`smithy_query(query="shape",
    /// shape="<the type>")`), and the values in the order the SERVICE lists them.
    ///
    /// The rows span the class along the value COUNT (two, three and four values), along how
    /// far the stated order moves (a swap, a rotation, a full reshuffle) and along the shape
    /// of a value's text (one word, several words, a trailing abbreviation). `Granularity`
    /// is the type none of the refusals behind this table's other rows covers, so no row is
    /// a transcript of the others.
    const STATED_VALUE_SETS: &[(&str, &[&str], &[&str])] = &[
        (
            "Granularity",
            &["DAILY", "MONTHLY", "HOURLY"],
            &["MONTHLY", "HOURLY", "DAILY"],
        ),
        (
            "AnalysisType",
            &["MAX_SAVINGS", "CUSTOM_COMMITMENT", "TARGET_AVERAGE_COVERAGE"],
            &["CUSTOM_COMMITMENT", "TARGET_AVERAGE_COVERAGE", "MAX_SAVINGS"],
        ),
        (
            "AnomalyFeedbackType",
            &["YES", "NO", "PLANNED_ACTIVITY"],
            &["NO", "YES", "PLANNED_ACTIVITY"],
        ),
        (
            "ApproximationDimension",
            &["SERVICE", "RESOURCE"],
            &["RESOURCE", "SERVICE"],
        ),
        (
            "SupportedSavingsPlansType",
            &[
                "COMPUTE_SP",
                "EC2_INSTANCE_SP",
                "SAGEMAKER_SP",
                "DATABASE_SP",
            ],
            &[
                "DATABASE_SP",
                "SAGEMAKER_SP",
                "COMPUTE_SP",
                "EC2_INSTANCE_SP",
            ],
        ),
        (
            "RecommendationTarget",
            &["SAME_INSTANCE_FAMILY", "CROSS_INSTANCE_FAMILY"],
            &["CROSS_INSTANCE_FAMILY", "SAME_INSTANCE_FAMILY"],
        ),
    ];

    /// The generic constraint report over one violation, as the framework renders it.
    fn generic_report(path: &str, requirement: &str) -> String {
        format!(
            "1 validation error detected: Value 'whatever the caller sent' at '{path}' failed \
             to satisfy constraint: {requirement}"
        )
    }

    /// RULE: a value outside an enumerated type keeps the generic constraint report, with
    /// that type's value set listed in the order the SERVICE lists it — the rejected value
    /// and the member path staying as the framework reported them.
    #[test]
    fn an_enum_value_set_is_listed_in_the_order_the_service_lists_it() {
        for (enumerated, modelled, stated) in STATED_VALUE_SETS {
            let reported = violation("someMember", ViolationKind::EnumValue(owned(modelled)));
            let refused = service_refusal(std::slice::from_ref(&reported)).unwrap_or_else(|| {
                panic!("case {enumerated:?}: expected the value set to be listed by the service")
            });
            assert_eq!(
                (refused.code.as_str(), refused.message.as_str()),
                (
                    VALIDATION_EXCEPTION,
                    generic_report(
                        "someMember",
                        &format!("Member must satisfy enum value set: [{}]", stated.join(", "))
                    )
                    .as_str()
                ),
                "case {enumerated:?}: got {refused:?}"
            );
        }
    }

    /// The order belongs to the enumerated TYPE: the same values reported in another order —
    /// the one the crate's generated value lists carry, which is alphabetical and not the
    /// model's — are listed exactly the same way, and so is a member at any depth.
    #[test]
    fn the_listed_order_follows_the_values_and_not_how_they_were_reported() {
        for (enumerated, modelled, stated) in STATED_VALUE_SETS {
            let mut otherwise = owned(modelled);
            otherwise.sort();
            let reported = violation(
                "configuration.1.member.someMember",
                ViolationKind::EnumValue(otherwise),
            );
            // A set already reported in the order this service lists it needs no restating,
            // and the framework's own report is then what the caller sees.
            let message = service_refusal(std::slice::from_ref(&reported)).map_or_else(
                || {
                    envelope(std::slice::from_ref(&reported))
                        .expect("one violation renders an envelope")
                },
                |refused| refused.message,
            );
            assert_eq!(
                message,
                generic_report(
                    "configuration.1.member.someMember",
                    &format!("Member must satisfy enum value set: [{}]", stated.join(", "))
                ),
                "case {enumerated:?}: a reported order must not change the listed one, got \
                 {message:?}"
            );
        }
    }

    /// Every enumerated type of this model, from the crate's generated value lists
    /// (`crate::ops::types`), including the two largest ones no row above pins an order of.
    const MODELLED_VALUE_SETS: &[(&str, &[&str])] = &[
        ("Granularity", crate::ops::types::GRANULARITY_VALUES),
        ("AnalysisType", crate::ops::types::ANALYSIS_TYPE_VALUES),
        (
            "AnomalyFeedbackType",
            crate::ops::types::ANOMALY_FEEDBACK_TYPE_VALUES,
        ),
        (
            "ApproximationDimension",
            crate::ops::types::APPROXIMATION_DIMENSION_VALUES,
        ),
        (
            "SupportedSavingsPlansType",
            crate::ops::types::SUPPORTED_SAVINGS_PLANS_TYPE_VALUES,
        ),
        (
            "RecommendationTarget",
            crate::ops::types::RECOMMENDATION_TARGET_VALUES,
        ),
        ("Dimension", crate::ops::types::DIMENSION_VALUES),
        ("MatchOption", crate::ops::types::MATCH_OPTION_VALUES),
    ];

    /// The listed set is an ORDER OF the modelled set, never a different set: the values a
    /// member admits are the model's, whatever order they are listed in. Checked for every
    /// enumerated type the crate carries a value list for, so a type no recording pins an
    /// order of is still only re-ordered.
    #[test]
    fn the_listed_value_set_holds_exactly_the_modelled_values() {
        for (enumerated, modelled) in MODELLED_VALUE_SETS {
            let reported = violation("someMember", ViolationKind::EnumValue(owned(modelled)));
            let listed = match service_value_set(&reported).kind {
                ViolationKind::EnumValue(listed) => listed,
                other => panic!("case {enumerated:?}: expected an enum violation, got {other:?}"),
            };
            assert!(
                same_values(modelled, &listed) && listed.len() == modelled.len(),
                "case {enumerated:?}: the listed set {listed:?} must hold exactly the modelled \
                 values {modelled:?}"
            );
        }
    }

    /// The `@pattern` of `ZonedDateTime`, the shape `ListCostCategoryDefinitions`'
    /// `EffectiveOn` targets (`smithy_query(query="shape", shape="ZonedDateTime")`, which
    /// also declares `@length(min: 20, max: 25)`).
    const ZONED_DATE_TIME_PATTERN: &str =
        r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(([+-]\d\d:\d\d)|Z)$";

    /// The `@pattern` of `RecommendationDetailId` (`smithy_query(query="shape",
    /// shape="RecommendationDetailId")`, which also declares `@length(min: 36, max: 36)`).
    const RECOMMENDATION_DETAIL_ID_PATTERN: &str =
        r"^[\S\s]{8}-[\S\s]{4}-[\S\s]{4}-[\S\s]{4}-[\S\s]{12}$";

    /// RULE: where one member broke SEVERAL requirements, the expression that member's value
    /// had to match is stated before the bounds on it — the validating walk reports the bound
    /// first — and the members themselves stay in the order the walk found them.
    ///
    /// The table spans the class along the other requirement (a length floor, a length
    /// ceiling, a value set), along the member (two shapes declaring an expression and a
    /// bound, one of them nested) and along how many members a refusal names.
    #[test]
    fn a_members_expression_is_stated_before_the_bounds_on_it() {
        let cases = [
            (
                "a timestamp under its length floor and outside its expression",
                vec![
                    violation("effectiveOn", ViolationKind::MinLength(20)),
                    violation(
                        "effectiveOn",
                        ViolationKind::Pattern(ZONED_DATE_TIME_PATTERN.to_string()),
                    ),
                ],
                vec![
                    violation(
                        "effectiveOn",
                        ViolationKind::Pattern(ZONED_DATE_TIME_PATTERN.to_string()),
                    ),
                    violation("effectiveOn", ViolationKind::MinLength(20)),
                ],
            ),
            (
                "an id under its fixed length and outside its expression",
                vec![
                    violation("recommendationDetailId", ViolationKind::MinLength(36)),
                    violation(
                        "recommendationDetailId",
                        ViolationKind::Pattern(RECOMMENDATION_DETAIL_ID_PATTERN.to_string()),
                    ),
                ],
                vec![
                    violation(
                        "recommendationDetailId",
                        ViolationKind::Pattern(RECOMMENDATION_DETAIL_ID_PATTERN.to_string()),
                    ),
                    violation("recommendationDetailId", ViolationKind::MinLength(36)),
                ],
            ),
            (
                "a nested member over its length ceiling and outside its expression",
                vec![
                    violation(
                        "costCategory.rules.1.member.value",
                        ViolationKind::MaxLength(25),
                    ),
                    violation(
                        "costCategory.rules.1.member.value",
                        ViolationKind::Pattern(ZONED_DATE_TIME_PATTERN.to_string()),
                    ),
                ],
                vec![
                    violation(
                        "costCategory.rules.1.member.value",
                        ViolationKind::Pattern(ZONED_DATE_TIME_PATTERN.to_string()),
                    ),
                    violation(
                        "costCategory.rules.1.member.value",
                        ViolationKind::MaxLength(25),
                    ),
                ],
            ),
            (
                "two members, one of them breaking its expression as well as a bound",
                vec![
                    violation("nextToken", ViolationKind::MaxLength(8192)),
                    violation("effectiveOn", ViolationKind::MinLength(20)),
                    violation(
                        "effectiveOn",
                        ViolationKind::Pattern(ZONED_DATE_TIME_PATTERN.to_string()),
                    ),
                ],
                vec![
                    violation("nextToken", ViolationKind::MaxLength(8192)),
                    violation(
                        "effectiveOn",
                        ViolationKind::Pattern(ZONED_DATE_TIME_PATTERN.to_string()),
                    ),
                    violation("effectiveOn", ViolationKind::MinLength(20)),
                ],
            ),
        ];

        for (label, walked, stated) in cases {
            let refused = service_refusal(&walked)
                .unwrap_or_else(|| panic!("case {label:?}: expected the clauses to be reordered"));
            let expected = envelope(&stated).expect("the clauses render an envelope");
            assert_eq!(
                (refused.code.as_str(), refused.message.as_str()),
                (VALIDATION_EXCEPTION, expected.as_str()),
                "case {label:?}: got {refused:?}"
            );
        }
    }

    /// Everything else keeps the framework's generic report untouched — including a
    /// same-named member of an UNRELATED shape, which is what stops a row written for one
    /// member from spreading to another added later.
    ///
    /// A member whose shape this service publishes an expression of its own for is stated
    /// rather than kept, which is [`a_pattern_clause_quotes_the_published_expression`]'s.
    #[test]
    fn every_other_violation_keeps_the_generic_report() {
        let cases = [
            (
                "a context member failing a constraint that is not the enum",
                violation("context", ViolationKind::MaxLength(8)),
            ),
            (
                "a granularity member failing a constraint that is not the enum",
                violation("granularity", ViolationKind::MaxLength(7)),
            ),
            (
                "another absent required member",
                absent("anomalyMonitor"),
            ),
            (
                "a page size outside a range that is not the recommendation one",
                violation("pageSize", ViolationKind::MaxValue("100".to_string())),
            ),
            (
                "another member outside the same numeric bound",
                violation("maxResults", ViolationKind::MaxValue("6000".to_string())),
            ),
            (
                "an absent member of some other metric-shaped name",
                absent("metric"),
            ),
            (
                "a member failing a pattern this service does not word itself",
                violation(
                    "recommendationDetailId",
                    // The `@pattern` of `RecommendationDetailId` (`smithy_query(query="shape",
                    // shape="RecommendationDetailId")`), published as the model writes it.
                    ViolationKind::Pattern(
                        r"^[\S\s]{8}-[\S\s]{4}-[\S\s]{4}-[\S\s]{4}-[\S\s]{12}$".to_string(),
                    ),
                ),
            ),
        ];
        for (label, violation) in cases {
            assert_eq!(
                service_refusal(std::slice::from_ref(&violation)),
                None,
                "case {label:?}: expected the framework's own wording"
            );
        }
    }

    /// RULE: the expression a `@pattern` clause quotes is the one this service PUBLISHES for
    /// the shape the value was checked against — which belongs to the shape, so it is the
    /// same expression at every member targeting it, and is the model's own text for a shape
    /// this service publishes no expression of its own for.
    ///
    /// The table spans the four shapes with an expression of their own (reached at member
    /// paths the issue did not cite as well, two of them nested inside a structure), the
    /// shapes published as the model writes them, and a date-shaped member that takes no
    /// sentence of the service's.
    #[test]
    fn a_pattern_clause_quotes_the_published_expression() {
        // The expressions AWS reports for this service's own ARN and date shapes: the ARN
        // scoped to this service's namespace, each without the pair a whole-value expression
        // is wrapped in. Written out here rather than read off the source, so the text is
        // pinned and not merely echoed.
        let published_arn = r"arn:aws[-a-z0-9]*:(ce):[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+";
        let published_date = r"(\d{4}-\d{2}-\d{2})(T\d{2}:\d{2}:\d{2}Z)?";
        // The class AWS reports for a cost category label: the declared one with `:` inside it.
        let published_label = r"^(?! )[\p{L}\p{N}\p{Z}-_:]*(?<! )$";
        let cases = [
            (
                "a cost category ARN",
                violation(
                    "costCategoryArn",
                    ViolationKind::Pattern(ARN_PATTERN.to_string()),
                ),
                published_arn,
            ),
            (
                "the ARN of a tagged resource",
                violation(
                    "resourceArn",
                    ViolationKind::Pattern(ARN_PATTERN.to_string()),
                ),
                published_arn,
            ),
            (
                "a date-shaped member that is not a period's start or end",
                violation(
                    "backfillFrom",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
                published_date,
            ),
            (
                "a date nested in an anomaly's interval",
                violation(
                    "dateInterval.startDate",
                    ViolationKind::Pattern(YEAR_MONTH_DAY_PATTERN.to_string()),
                ),
                published_date,
            ),
            (
                "a timestamp, published as the model writes it",
                violation(
                    "effectiveOn",
                    ViolationKind::Pattern(ZONED_DATE_TIME_PATTERN.to_string()),
                ),
                ZONED_DATE_TIME_PATTERN,
            ),
            (
                "a recommendation detail id, published as the model writes it",
                violation(
                    "recommendationDetailId",
                    ViolationKind::Pattern(RECOMMENDATION_DETAIL_ID_PATTERN.to_string()),
                ),
                RECOMMENDATION_DETAIL_ID_PATTERN,
            ),
            (
                "a free-text member, published without the anchors the model writes",
                violation("searchString", ViolationKind::Pattern(FREE_TEXT_PATTERN.to_string())),
                r"[\S\s]*",
            ),
            (
                "the name a cost category definition carries",
                violation(
                    "name",
                    ViolationKind::Pattern(
                        super::super::unapplied_patterns::COST_CATEGORY_LABEL_PATTERN.to_string(),
                    ),
                ),
                published_label,
            ),
            (
                "a cost category key inside a threshold expression",
                violation(
                    "anomalySubscription.thresholdExpression.costCategories.key",
                    ViolationKind::Pattern(
                        super::super::unapplied_patterns::COST_CATEGORY_LABEL_PATTERN.to_string(),
                    ),
                ),
                published_label,
            ),
        ];

        for (label, reported, published) in cases {
            let requirement =
                format!("Member must satisfy regular expression pattern: {published}");
            let expected = generic_report(&reported.path, &requirement);
            let message = service_refusal(std::slice::from_ref(&reported)).map_or_else(
                || {
                    envelope(std::slice::from_ref(&reported))
                        .expect("one violation renders an envelope")
                },
                |refused| {
                    assert_eq!(
                        refused.code, VALIDATION_EXCEPTION,
                        "case {label:?}: got {refused:?}"
                    );
                    refused.message
                },
            );
            assert_eq!(
                message, expected,
                "case {label:?}: expected the clause to quote {published:?}, got {message:?}"
            );
        }
    }

    /// The other half of the table above: the published expression of a shape is the model's
    /// own text with the wrapping pair dropped, for this service's ARN with its service
    /// segment pinned to this service's namespace, and for a cost category label with the one
    /// character the service admits beyond the declared class inside it. Stated as a
    /// derivation so the pinned texts cannot drift from the `@pattern`s they are published
    /// for.
    #[test]
    fn a_published_expression_is_the_modelled_one_this_service_scopes() {
        assert_eq!(
            quoted_pattern(YEAR_MONTH_DAY_PATTERN),
            ::service_common::validation::unanchored(YEAR_MONTH_DAY_PATTERN),
            "case \"the date shape\": the published expression is the declared one without \
             its wrapping pair"
        );
        let published_arn = quoted_pattern(ARN_PATTERN);
        let modelled_arn = ::service_common::validation::unanchored(ARN_PATTERN);
        assert_eq!(
            published_arn.replace("(ce)", "[a-z0-9]+"),
            modelled_arn,
            "case \"this service's ARN shape\": the published expression is the declared one \
             without its wrapping pair and with the service segment pinned, got \
             {published_arn:?} against {modelled_arn:?}"
        );
        let declared_label = super::super::unapplied_patterns::COST_CATEGORY_LABEL_PATTERN;
        let published_label = quoted_pattern(declared_label);
        assert_eq!(
            published_label.replacen(":]", "]", 1),
            declared_label,
            "case \"the cost category label shapes\": the published expression is the declared \
             one with one more character inside its class, got {published_label:?} against \
             {declared_label:?}"
        );
    }

    /// An enumerated type the service does not word a sentence of its own for keeps the
    /// generic report as well — the framework's envelope, clause, member path and echoed
    /// value, over exactly the values the member admits. Only the ORDER of those values is
    /// the service's, so this says nothing about it.
    ///
    /// The table spans a type of the model, a type whose values are exactly the subset one
    /// operation narrows its member to (which is not a narrowing, so no sentence of the
    /// service's applies), and three sets that are near misses of a type the service DOES
    /// word itself — which is what stops a row written for one type from spreading to
    /// another added later.
    #[test]
    fn an_enum_the_service_does_not_word_itself_keeps_the_generic_clause() {
        let cases = [
            (
                "a context member of an unrelated enum",
                violation(
                    "context",
                    ViolationKind::EnumValue(owned(&["ALPHA", "BETA", "GAMMA", "DELTA"])),
                ),
            ),
            (
                "a context member checked against exactly the admissible set",
                violation(
                    "context",
                    ViolationKind::EnumValue(owned(&ADMISSIBLE_CONTEXTS)),
                ),
            ),
            (
                "another enum member this service does not word itself",
                violation("dimension", ViolationKind::EnumValue(context_enum())),
            ),
            (
                "a lookback period member of an unrelated enum",
                violation(
                    "lookbackPeriodInDays",
                    ViolationKind::EnumValue(owned(&["SEVEN_DAYS", "NINETY_DAYS"])),
                ),
            ),
            (
                "a granularity member of an unrelated enum",
                violation(
                    "granularity",
                    ViolationKind::EnumValue(owned(&["HOURLY", "WEEKLY"])),
                ),
            ),
            (
                "a group definition type member of an unrelated enum",
                violation(
                    "groupBy.1.member.type",
                    ViolationKind::EnumValue(owned(&["DIMENSION", "RESOURCE"])),
                ),
            ),
        ];
        for (label, reported) in cases {
            let ViolationKind::EnumValue(admitted) = reported.kind.clone() else {
                panic!("case {label:?}: every row of this table is an enum violation")
            };
            let message = service_refusal(std::slice::from_ref(&reported)).map_or_else(
                || {
                    envelope(std::slice::from_ref(&reported))
                        .expect("one violation renders an envelope")
                },
                |refused| {
                    assert_eq!(
                        refused.code, VALIDATION_EXCEPTION,
                        "case {label:?}: got {refused:?}"
                    );
                    refused.message
                },
            );
            let listed: Vec<String> = message
                .split_once("enum value set: [")
                .and_then(|(_, tail)| tail.strip_suffix(']'))
                .unwrap_or_else(|| {
                    panic!("case {label:?}: expected an enum-set clause, got {message:?}")
                })
                .split(", ")
                .map(str::to_string)
                .collect();
            assert_eq!(
                message,
                generic_report(
                    &reported.path,
                    &format!("Member must satisfy enum value set: [{}]", listed.join(", "))
                ),
                "case {label:?}: expected the framework's generic report"
            );
            let admits: Vec<&str> = admitted.iter().map(String::as_str).collect();
            assert!(
                listed.len() == admits.len() && same_values(&admits, &listed),
                "case {label:?}: expected exactly the admitted values {admits:?}, got {listed:?}"
            );
        }
    }

    /// A refusal naming SEVERAL violations: the service's sentence for a member it words
    /// itself answers alone, and a restated value set is restated inside the whole report.
    #[test]
    fn several_violations_are_worded_together() {
        let granularity = violation("granularity", ViolationKind::EnumValue(granularity_enum()));
        let length = violation("searchString", ViolationKind::MaxLength(1024));

        let refused = service_refusal(&[granularity.clone(), length.clone()])
            .expect("case \"a restated value set beside another violation\": expected a rewording");
        assert_eq!(
            refused.message,
            "2 validation errors detected: Value 'whatever the caller sent' at 'granularity' \
             failed to satisfy constraint: Member must satisfy enum value set: [MONTHLY, \
             HOURLY, DAILY]; Value 'whatever the caller sent' at 'searchString' failed to \
             satisfy constraint: Member must have length less than or equal to 1024",
            "case \"a restated value set beside another violation\": got {refused:?}"
        );

        let refused = service_refusal(&[absent("metrics"), length])
            .expect("case \"a service-worded member beside another violation\": expected a \
                     rewording");
        assert_eq!(
            refused.message, MISSING_METRICS_REFUSAL,
            "case \"a service-worded member beside another violation\": got {refused:?}"
        );
    }
}
