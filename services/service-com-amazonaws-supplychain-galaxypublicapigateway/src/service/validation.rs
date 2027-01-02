// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The framework walks the modelled constraints and hands [`Refusal`] to `service.rs`
//! STRUCTURALLY — one [`Violation`] per offending value, carrying the path it sits at,
//! what it failed and what it held — and leaves the wording to the service, because no
//! model records it. This module is that wording for every modelled input constraint of
//! this service: one formatter, reached by every operation's boundary validation, so no
//! operation can word a constraint refusal its own way.
//!
//! The rule it implements, as AWS Supply Chain states a rejected input:
//!
//! * the clause names the offending MEMBER PATH and the CONSTRAINT that member violated,
//!   and NOTHING of the value the caller sent. An absent member is the one exception,
//!   reported as the `null` it was — a fact of the request's shape rather than a rendering
//!   of a value. Echoing the value is wrong here whatever the member: the service's
//!   recorded constraint refusals state the member and the requirement alone, and this
//!   service's data-plane payload (`SendDataIntegrationEvent$data`) is `@sensitive`, so
//!   reproducing caller input in an error body is the wrong default for the whole service
//!   — which is also the treatment the framework already gives a `@sensitive` member, here
//!   applied to every member;
//! * the requirement is stated in AWS's own vocabulary for each constraint — a bound on a
//!   length, a bound on a value, a regular expression, an enumerated value set, the
//!   uniqueness of a collection's elements — with the bound taken from the MODEL, so the
//!   number a refusal quotes is the one the model declares and cannot drift from it;
//! * an ENUMERATED value set is listed as the SERVICE publishes it — its own membership and
//!   its own order, which a published model does not always share
//!   ([`published_value_sets`], whose rows the tree's own
//!   [`::service_common::validation_message::in_stated_enum_order`] applies) — so a client
//!   reading a refusal to learn the accepted values is shown the ones that really are accepted;
//! * a constraint broken by an ELEMENT of a collection is one validation error about the
//!   COLLECTION member: the clause names the member holding the elements and never an
//!   element's position, and the requirement the elements failed is nested inside AWS's
//!   list-member wrapper, `Member must satisfy constraint: [ … ]`
//!   ([`::service_common::validation_message::element_set_requirement`], the tree's one
//!   statement of that wrapper). Two offending elements of one collection are therefore
//!   still one clause. A map ENTRY is not such an element, and which of the two a member is is
//!   read off the MODEL rather than off the path's spelling ([`scalar_element_of`]);
//! * a regular expression is quoted as the service PUBLISHES it, which is the model's text
//!   without the whole-value anchors the model writes around it: the `^` / `$` are how
//!   Smithy turns a find into a whole-string match rather than part of the character
//!   grammar, so a client that lifts the expression out of the message and re-validates
//!   locally gets the expression the service advertises. The CHECK still runs the model's
//!   pattern exactly as written — only this rendering drops the pair, through the tree's one
//!   reading of it ([`::service_common::validation::unanchored`]);
//! * the clauses are wrapped in AWS's envelope, which counts them: one violation reads
//!   `1 validation error detected: …`, several read `N validation errors detected: …`
//!   joined by `; `.
//!
//! Nothing here is keyed to an operation, a member name or a value: the rule is applied to
//! whatever [`Violation`] the walk produces, so it holds for every constrained member of
//! every operation in this service — the `@range` on a listing's `maxResults`, the
//! `@length` on an event payload, an instance description or a tag key, the `@pattern` on
//! a `UUID` or a resource ARN, and the value set of an `eventType` alike.
//!
//! A violation class this module has no wording for declines the WHOLE refusal (`None`),
//! which keeps the framework's default sentence rather than inventing one:
//! [`ViolationKind`] is `#[non_exhaustive]`, so a class can be added upstream.

use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The error code this service answers an input-constraint violation with: its own
/// modelled `ValidationException`, which every operation of this service declares with
/// `@httpError 400` ("The input does not satisfy the constraints specified by an AWS
/// service"). It is the code the framework's default would have named too, restated
/// because `override_refusal` replaces code and message TOGETHER.
pub(crate) const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member path every listing of this service asks for a page size at.
pub(crate) const MAX_RESULTS: &str = "maxResults";

/// The value sets this service publishes for its enumerated members, which is what a refusal
/// lists and what such a member is admitted against.
pub(crate) mod published_value_sets;

/// The member path every tagging operation of this service carries a resource's tags at,
/// and so the path a refusal of the `TagMap` `@length` sits at whether the boundary walk or
/// a handler established it.
pub(crate) const TAGS: &str = "tags";

/// The bounds one listing's page size is held to: the `@range` the model declares on that
/// listing's OWN page-size shape, both ends INCLUSIVE.
///
/// A page size is judged against the bounds of the member the request spells it at, and never
/// against a bound borrowed from another listing: the six page-size shapes of this service do
/// not all declare the same `@range`, so one shared number would quote a bound the member it
/// was quoted for does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageSizeBounds {
    /// The smallest page the member admits — the `@range` minimum, inclusive.
    pub(crate) minimum: i32,
    /// The largest — the `@range` maximum, inclusive.
    pub(crate) maximum: i32,
}

/// The smallest page the INSTANCES listing serves.
///
/// A page size is "the maximum number of instances to fetch in this paginated request"
/// (`ListInstancesRequest$maxResults`, this service's Smithy model), and that member's shape
/// publishes a `@range` minimum of zero while the service's own validator refuses a listing
/// asked for fewer than ONE — a page of none is not a page — naming one as the value the
/// member must be at least. The published floor is the one number of these six shapes' ranges
/// the service does not hold to, so it is stated here rather than read off the shape; every
/// other bound of every other page-size member is the shape's own.
pub(crate) const SMALLEST_INSTANCES_PAGE: i32 = 1;

impl PageSizeBounds {
    /// The bounds a page-size shape's `@range` declares.
    const fn declared(minimum: i32, maximum: i32) -> Self {
        Self { minimum, maximum }
    }
}

/// The `@range` each of this service's page-size shapes declares, as the shape the listing's
/// `maxResults` targets (`smithy_query(query="shape",
/// shape="InstanceMaxResults,DataIntegrationFlowMaxResults,DataLakeDatasetMaxResults,
/// DataLakeNamespaceMaxResults,DataIntegrationEventMaxResults,
/// DataIntegrationFlowExecutionMaxResults")`). Three of them state a minimum of zero and
/// three a minimum of one; every one of them states a maximum of twenty. Each constant is
/// held against the model on disk by the crate's own suite, so a bound cannot drift from the
/// shape it is quoted for — except the INSTANCES listing's minimum, which is the one the
/// service requires rather than the one its shape publishes ([`SMALLEST_INSTANCES_PAGE`]).
pub(crate) const INSTANCE_MAX_RESULTS: PageSizeBounds =
    PageSizeBounds::declared(SMALLEST_INSTANCES_PAGE, 20);
/// See [`INSTANCE_MAX_RESULTS`].
pub(crate) const DATA_INTEGRATION_FLOW_MAX_RESULTS: PageSizeBounds =
    PageSizeBounds::declared(0, 20);
/// See [`INSTANCE_MAX_RESULTS`].
pub(crate) const DATA_LAKE_DATASET_MAX_RESULTS: PageSizeBounds = PageSizeBounds::declared(0, 20);
/// See [`INSTANCE_MAX_RESULTS`].
pub(crate) const DATA_LAKE_NAMESPACE_MAX_RESULTS: PageSizeBounds = PageSizeBounds::declared(1, 20);
/// See [`INSTANCE_MAX_RESULTS`].
pub(crate) const DATA_INTEGRATION_EVENT_MAX_RESULTS: PageSizeBounds =
    PageSizeBounds::declared(1, 20);
/// See [`INSTANCE_MAX_RESULTS`].
pub(crate) const DATA_INTEGRATION_FLOW_EXECUTION_MAX_RESULTS: PageSizeBounds =
    PageSizeBounds::declared(1, 20);

/// The page size a listing asked for, or the message the request is refused with: this
/// service's constraint wording for a `maxResults` outside `bounds`, the `@range` the member
/// it was asked at declares.
///
/// Asked by every listing of this service with its own member's bounds, so a page size is held
/// to the range the model publishes for THAT member and a refusal quotes that member's own
/// number. Both ends are inclusive: a request asking for the largest page the member admits is
/// served, never refused at the top of its own range.
///
/// WHEN a bound is judged is the SURFACE's, not this function's. Most listings of this service
/// keep `maxResults` on the boundary walk, which holds it to the same `@range` before any
/// handler runs and whatever the request addresses; this call then restates the bounds the walk
/// already applied, so the page a listing cuts can never be sized outside its member's range.
/// The DATA-INTEGRATION FLOW listing is the one whose recorded refusals put its page size on
/// both sides of the address: a page size under the minimum is answered before the addressed
/// instance is authorized ([`page_size_minimum`]) and one over the maximum only after
/// (see [`super::instance_authorization`]), so an instance this account does not hold is
/// answered as that authorization failure rather than as a page size to correct in a request
/// that could not have been served either way. That is why its member alone is kept off the
/// walk (`skip_validation` on its input type).
pub(crate) fn page_size(max_results: i32, bounds: PageSizeBounds) -> Result<usize, String> {
    page_size_minimum(max_results, bounds)?;
    if max_results > bounds.maximum {
        return Err(one_violation_message(
            MAX_RESULTS,
            ViolationKind::MaxValue(bounds.maximum.to_string()),
        ));
    }
    // Inside the declared range the conversion cannot fail; one that somehow did is
    // answered as the same refusal rather than read as a page of nothing.
    usize::try_from(max_results).map_err(|_| {
        one_violation_message(
            MAX_RESULTS,
            ViolationKind::MinValue(bounds.minimum.to_string()),
        )
    })
}

/// The MINIMUM half of [`page_size`], asked on its own: `Ok(())` for a page size at or above
/// the `@range` minimum `bounds` declares, else the message the request is refused with.
///
/// Asked by the one listing whose page size is kept off the boundary walk, BEFORE it resolves
/// the call's address, because that is where its recorded refusal of a page size under the
/// minimum is answered: such a request is refused whatever instance it names, exactly as the
/// boundary walk refuses every other member it can judge without reading the store.
pub(crate) fn page_size_minimum(max_results: i32, bounds: PageSizeBounds) -> Result<(), String> {
    if max_results < bounds.minimum {
        return Err(one_violation_message(
            MAX_RESULTS,
            ViolationKind::MinValue(bounds.minimum.to_string()),
        ));
    }
    Ok(())
}

/// The requirement a violation states, worded as this service words it. `None` for a class
/// this service has no wording for.
fn requirement(kind: &ViolationKind) -> Option<String> {
    let text = match kind {
        ViolationKind::MissingRequiredMember => "Member must not be null".to_string(),
        ViolationKind::MinLength(min) => {
            format!("Member must have length greater than or equal to {min}")
        }
        ViolationKind::MaxLength(max) => {
            format!("Member must have length less than or equal to {max}")
        }
        ViolationKind::MinValue(min) => {
            format!("Member must have value greater than or equal to {min}")
        }
        ViolationKind::MaxValue(max) => {
            format!("Member must have value less than or equal to {max}")
        }
        ViolationKind::Pattern(pattern) => {
            // The expression as the service publishes it: the model's text without the
            // whole-value anchors it writes around it (see the module docs).
            let published = ::service_common::validation::unanchored(pattern);
            format!("Member must satisfy regular expression pattern: {published}")
        }
        ViolationKind::EnumValue(allowed) => {
            // The set as the SERVICE publishes it, restated before the clause is built
            // ([`clause`]); a set this service publishes no reading of arrives here exactly as
            // the model declared it.
            format!("Member must satisfy enum value set: [{}]", allowed.join(", "))
        }
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return None,
    };
    Some(text)
}

/// One clause of the envelope under construction: the subject, the member path it names, and
/// the requirements stated at that member.
///
/// A clause carries several requirements only when it is stated at a COLLECTION member for
/// constraints its ELEMENTS broke: those are ONE validation error about that member, so the
/// requirements its elements failed are collected into one nested set rather than counted as a
/// clause each.
struct Clause {
    subject: &'static str,
    path: String,
    requirements: Vec<String>,
    over_elements: bool,
}

impl Clause {
    /// The clause as the envelope carries it.
    fn stated(&self) -> String {
        let requirement = if self.over_elements {
            ::service_common::validation_message::element_set_requirement(&self.requirements)
        } else {
            self.requirements.join(", ")
        };
        format!(
            "{} at '{}' failed to satisfy constraint: {requirement}",
            self.subject, self.path
        )
    }
}

/// One violation as a clause of the envelope, or `None` for a class this service has no
/// wording for.
///
/// Two readings are made of the violation before the clause is built, and both are the tree's
/// own. An enumerated value set is restated as the SERVICE publishes it
/// ([`::service_common::validation_message::in_stated_enum_order`] over
/// [`published_value_sets::STATED_VALUE_SETS`]). And the member path is the one the clause
/// NAMES, which for a constraint an ELEMENT of a collection broke is the collection member
/// itself ([`scalar_element_of`]): the element's position is a reading of the request rather
/// than a member the request's shape has.
fn clause(violation: &Violation) -> Option<Clause> {
    let violation = ::service_common::validation_message::in_stated_enum_order(
        violation,
        published_value_sets::STATED_VALUE_SETS,
    );
    let requirement = requirement(&violation.kind)?;
    // The value is never rendered. An absent member is reported as the `null` it was,
    // which is the shape of the request rather than a value the caller sent.
    let subject = match &violation.kind {
        ViolationKind::MissingRequiredMember => "Value null",
        _ => "Value",
    };
    let (path, over_elements) = match scalar_element_of(&violation.path) {
        Some(collection) => (collection.to_string(), true),
        None => (violation.path.clone(), false),
    };
    Some(Clause {
        subject,
        path,
        requirements: vec![requirement],
        over_elements,
    })
}

/// Every operation input of this service, which is where a member path a refusal names is read
/// against the model ([`scalar_element_of`]).
///
/// ALL of them, not the ones one refusal happens to name: the refusal seam is handed violations
/// alone and does not say which operation the request reached, and the rule holds for every
/// collection of every operation. `grep -h 'const INPUT_SCHEMA' src/ops/*.rs` names exactly
/// these statics.
const INPUT_SCHEMAS: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::CREATE_BILL_OF_MATERIALS_IMPORT_JOB_INPUT_SCHEMA,
    crate::ops::types::CREATE_DATA_INTEGRATION_FLOW_INPUT_SCHEMA,
    crate::ops::types::CREATE_DATA_LAKE_DATASET_INPUT_SCHEMA,
    crate::ops::types::CREATE_DATA_LAKE_NAMESPACE_INPUT_SCHEMA,
    crate::ops::types::CREATE_INSTANCE_INPUT_SCHEMA,
    crate::ops::types::DELETE_DATA_INTEGRATION_FLOW_INPUT_SCHEMA,
    crate::ops::types::DELETE_DATA_LAKE_DATASET_INPUT_SCHEMA,
    crate::ops::types::DELETE_DATA_LAKE_NAMESPACE_INPUT_SCHEMA,
    crate::ops::types::DELETE_INSTANCE_INPUT_SCHEMA,
    crate::ops::types::GET_BILL_OF_MATERIALS_IMPORT_JOB_INPUT_SCHEMA,
    crate::ops::types::GET_DATA_INTEGRATION_EVENT_INPUT_SCHEMA,
    crate::ops::types::GET_DATA_INTEGRATION_FLOW_EXECUTION_INPUT_SCHEMA,
    crate::ops::types::GET_DATA_INTEGRATION_FLOW_INPUT_SCHEMA,
    crate::ops::types::GET_DATA_LAKE_DATASET_INPUT_SCHEMA,
    crate::ops::types::GET_DATA_LAKE_NAMESPACE_INPUT_SCHEMA,
    crate::ops::types::GET_INSTANCE_INPUT_SCHEMA,
    crate::ops::types::LIST_DATA_INTEGRATION_EVENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_DATA_INTEGRATION_FLOWS_INPUT_SCHEMA,
    crate::ops::types::LIST_DATA_INTEGRATION_FLOW_EXECUTIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_DATA_LAKE_DATASETS_INPUT_SCHEMA,
    crate::ops::types::LIST_DATA_LAKE_NAMESPACES_INPUT_SCHEMA,
    crate::ops::types::LIST_INSTANCES_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::SEND_DATA_INTEGRATION_EVENT_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_DATA_INTEGRATION_FLOW_INPUT_SCHEMA,
    crate::ops::types::UPDATE_DATA_LAKE_DATASET_INPUT_SCHEMA,
    crate::ops::types::UPDATE_DATA_LAKE_NAMESPACE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_INSTANCE_INPUT_SCHEMA,
];

/// The COLLECTION member a violation's path names a scalar ELEMENT of, and `None` for a path
/// that names none.
///
/// The spelling alone cannot decide it: the walk gives a list element its 1-based position and
/// a MAP entry the key the caller chose, then the same step into the collection after either,
/// so a key written in digits is spelled exactly like a position. WHICH of the two a member is,
/// is a property of the MODEL, and that is what is read
/// ([`::service_common::validation_message::declares_map_member`] over [`INPUT_SCHEMAS`], the
/// tree's one reading of what a member IS) — otherwise the clause a caller gets would be
/// decided by the text of their own key. The member is looked up by its OWN name
/// ([`::service_common::submitted_collections::declaring_member`]), because a nested collection
/// is declared by the structure holding it rather than by the operation's input.
fn scalar_element_of(path: &str) -> Option<&str> {
    let collection = ::service_common::validation::list_of_element(path)?;
    (!::service_common::validation_message::declares_map_member(
        INPUT_SCHEMAS,
        ::service_common::submitted_collections::declaring_member(collection),
    ))
    .then_some(collection)
}

/// The `ValidationException` message for a refused request: AWS's envelope over one clause
/// per offending member, in the order the walk found them.
///
/// `None` declines the whole refusal — see [`clause`].
pub(crate) fn envelope(violations: &[Violation]) -> Option<String> {
    let mut stated: Vec<Clause> = Vec::with_capacity(violations.len());
    for violation in violations {
        let clause = clause(violation)?;
        // A second constraint broken by the elements of a collection already stated at is part
        // of that one clause, and a requirement two elements broke is stated once.
        match stated.iter_mut().find(|other| {
            other.over_elements && clause.over_elements && other.path == clause.path
        }) {
            Some(other) => {
                for requirement in clause.requirements {
                    if !other.requirements.contains(&requirement) {
                        other.requirements.push(requirement);
                    }
                }
            }
            None => stated.push(clause),
        }
    }
    let clauses: Vec<String> = stated.iter().map(Clause::stated).collect();
    match clauses.len() {
        0 => None,
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
        n => Some(format!(
            "{n} validation errors detected: {}",
            clauses.join("; ")
        )),
    }
}

/// How this service states `refusal`, or `None` to keep the framework's wording.
/// Only an input-constraint refusal is reworded. An authentication refusal is a different
/// failure with a different code and status, and nothing about it is this service's to
/// word.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    match refusal {
        Refusal::Invalid(violations) => Some(Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message: envelope(violations)?,
        }),
        _ => None,
    }
}

/// The message a HANDLER refuses a `@length` MAXIMUM with, for a bound it counts itself:
/// the same clause and the same envelope the boundary walk words that member's modelled
/// `@length` in, so one modelled bound answers ONE sentence whatever established it.
///
/// `path` is the member path the violation sits at, as the request spells the member, and
/// `maximum` the bound as the handler counts it.
pub(crate) fn max_length_message(path: &str, maximum: usize) -> String {
    // The bound is a count of stored entries, which [`ViolationKind`] carries as the width the
    // walk reports a modelled `@length` in; the conversion lives here, so every
    // handler-enforced length bound of this service quotes its number exactly as a modelled
    // one does.
    let maximum = i64::try_from(maximum).unwrap_or(i64::MAX);
    one_violation_message(path, ViolationKind::MaxLength(maximum))
}

/// The message a HANDLER refuses one violation with, when the constraint it enforces is
/// one the model does not express (or understates) and so never reaches the boundary walk.
///
/// The same clause and the same envelope as a refusal the walk produced, so this service
/// states ONE wording for a rejected input whatever established it, and a handler cannot
/// word a constraint its own way. `path` is the member path the violation sits at, as the
/// request spells the member.
pub(crate) fn one_violation_message(path: &str, kind: ViolationKind) -> String {
    let violation = Violation {
        path: path.to_string(),
        kind,
        value: None,
        sensitive: false,
    };
    // One violation this module has wording for always renders; a class it does not word
    // is not reachable from a handler, which names the class itself.
    envelope(std::slice::from_ref(&violation)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` at `path`, holding `value` — as the framework's walk reports
    /// one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: the clause states the member path and the requirement, and never the value —
    /// whatever the violated constraint is, and whether or not the walk captured a value.
    ///
    /// The paths and bounds below are this service's own
    /// (`smithy_query(query="operation", operation="ListInstances,SendDataIntegrationEvent,CreateInstance")`),
    /// each row a different constraint class.
    #[test]
    fn no_clause_renders_the_value_the_caller_sent() {
        let rows = [
            (
                "a @range maximum",
                violation("maxResults", ViolationKind::MaxValue("20".to_string()), Some("21")),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                 less than or equal to 20",
            ),
            (
                "a @range minimum",
                violation("nextToken", ViolationKind::MinValue("0".to_string()), Some("-1")),
                "Value at 'nextToken' failed to satisfy constraint: Member must have value \
                 greater than or equal to 0",
            ),
            (
                // The bound is the one the member's own shape declares, whatever another
                // member of another listing declares ([`PageSizeBounds`]).
                "a @range minimum a listing's page size declares as zero",
                violation("maxResults", ViolationKind::MinValue("0".to_string()), Some("-1")),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                 greater than or equal to 0",
            ),
            (
                "a @length maximum on a payload",
                violation("data", ViolationKind::MaxLength(1_048_576), Some("{\"a\":1}")),
                "Value at 'data' failed to satisfy constraint: Member must have length less \
                 than or equal to 1048576",
            ),
            (
                "a @length minimum",
                violation("eventGroupId", ViolationKind::MinLength(1), Some("")),
                "Value at 'eventGroupId' failed to satisfy constraint: Member must have length \
                 greater than or equal to 1",
            ),
            (
                // The expression is quoted WITHOUT the whole-value anchors the model writes
                // around it, which is how the service publishes it.
                "a @pattern the model anchors at both ends",
                violation(
                    "instanceId",
                    ViolationKind::Pattern("^[a-f0-9]{8}$".to_string()),
                    Some("NOT-A-UUID"),
                ),
                "Value at 'instanceId' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: [a-f0-9]{8}",
            ),
            (
                // An expression the model leaves unanchored is quoted exactly as declared:
                // there is no pair to drop.
                "a @pattern the model leaves unanchored",
                violation(
                    "nextToken",
                    ViolationKind::Pattern("[a-f0-9]+".to_string()),
                    Some("ZZ"),
                ),
                "Value at 'nextToken' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: [a-f0-9]+",
            ),
            (
                // The set is listed as the SERVICE publishes it, not in the order the walk
                // read off the model ([`published_value_sets`]); the set a violation carries is
                // the whole value set the member admits, which is what the row is found by.
                "an enumerated value set this service publishes a reading of",
                violation(
                    "eventType",
                    ViolationKind::EnumValue(
                        crate::ops::types::DATA_INTEGRATION_EVENT_TYPE_VALUES
                            .iter()
                            .map(|value| (*value).to_string())
                            .collect(),
                    ),
                    Some("scn.data.nothing"),
                ),
                "Value at 'eventType' failed to satisfy constraint: Member must satisfy enum \
                 value set: [scn.data.dataset, scn.data.processheader, scn.data.inboundorder, \
                 scn.data.supplyplan, scn.data.processoperation, scn.data.shipment, \
                 scn.data.forecast, scn.data.shipmentstop, scn.data.processproduct, \
                 scn.data.inboundorderlineschedule, scn.data.reservation, \
                 scn.data.inventorylevel, scn.data.inboundorderline, \
                 scn.data.shipmentstoporder, scn.data.outboundshipment, \
                 scn.data.outboundorderline]",
            ),
            (
                // A set no published reading covers is listed exactly as declared.
                "an enumerated value set this service publishes no reading of",
                violation(
                    "fileType",
                    ViolationKind::EnumValue(
                        ["CSV", "JSON", "PARQUET"]
                            .iter()
                            .map(|value| (*value).to_string())
                            .collect(),
                    ),
                    Some("XML"),
                ),
                "Value at 'fileType' failed to satisfy constraint: Member must satisfy enum \
                 value set: [CSV, JSON, PARQUET]",
            ),
            (
                // A constraint an ELEMENT of a list broke is stated at the LIST, with the
                // element's requirement nested in the list-member wrapper.
                "a constraint one element of a list broke",
                violation("tagKeys.2.member", ViolationKind::MinLength(1), Some("")),
                "Value at 'tagKeys' failed to satisfy constraint: Member must satisfy \
                 constraint: [Member must have length greater than or equal to 1]",
            ),
            (
                // A map ENTRY is not a list element: which of the two a member is, is read off
                // the model, so a key written in DIGITS is not mistaken for a position.
                "a constraint the value of a map entry keyed in digits broke",
                violation("tags.2.member", ViolationKind::MaxLength(256), Some("x")),
                "Value at 'tags.2.member' failed to satisfy constraint: Member must have \
                 length less than or equal to 256",
            ),
            (
                // A map ENTRY is not a list element: its key is a segment of the path, so the
                // clause keeps the whole path the walk reported.
                "a constraint one entry of a map broke",
                violation("tags.1.member.key", ViolationKind::MinLength(1), Some("")),
                "Value at 'tags.1.member.key' failed to satisfy constraint: Member must have \
                 length greater than or equal to 1",
            ),
            (
                "@uniqueItems",
                violation("tagKeys", ViolationKind::UniqueItems, Some("team")),
                "Value at 'tagKeys' failed to satisfy constraint: Member must have unique \
                 values",
            ),
            (
                // The one exception: an absent member is reported as the `null` it was.
                "an absent required member",
                violation("instanceId", ViolationKind::MissingRequiredMember, None),
                "Value null at 'instanceId' failed to satisfy constraint: Member must not be \
                 null",
            ),
        ];
        for (case, violation, expected) in rows {
            let actual = clause(&violation).map(|clause| clause.stated());
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected the member-and-requirement clause, got {actual:?}"
            );
        }
    }

    /// RULE: every constraint the ELEMENTS of one collection broke is ONE validation error
    /// about that collection member, whose nested set states each requirement once.
    ///
    /// The rows differ in how many elements broke a constraint, whether they broke the SAME
    /// one, and whether another member broke one of its own beside them.
    #[test]
    fn the_elements_of_one_collection_are_one_validation_error() {
        let short = |position: usize| {
            violation(
                &format!("tagKeys.{position}.member"),
                ViolationKind::MinLength(1),
                Some(""),
            )
        };
        let long = |position: usize| {
            violation(
                &format!("tagKeys.{position}.member"),
                ViolationKind::MaxLength(128),
                Some("a-very-long-key"),
            )
        };
        let elsewhere = violation(
            "maxResults",
            ViolationKind::MaxValue("20".to_string()),
            Some("21"),
        );
        let rows: Vec<(&str, Vec<Violation>, &str)> = vec![
            (
                "one element",
                vec![short(1)],
                "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: \
                 Member must satisfy constraint: [Member must have length greater than or \
                 equal to 1]",
            ),
            (
                "two elements breaking the same constraint",
                vec![short(1), short(3)],
                "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: \
                 Member must satisfy constraint: [Member must have length greater than or \
                 equal to 1]",
            ),
            (
                "two elements breaking different constraints",
                vec![long(1), short(2)],
                "1 validation error detected: Value at 'tagKeys' failed to satisfy constraint: \
                 Member must satisfy constraint: [Member must have length less than or equal \
                 to 128, Member must have length greater than or equal to 1]",
            ),
            (
                "an element and another member",
                vec![short(1), elsewhere.clone()],
                "2 validation errors detected: Value at 'tagKeys' failed to satisfy \
                 constraint: Member must satisfy constraint: [Member must have length greater \
                 than or equal to 1]; Value at 'maxResults' failed to satisfy constraint: \
                 Member must have value less than or equal to 20",
            ),
        ];
        for (case, violations, expected) in rows {
            let actual = envelope(&violations);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected one clause per offending member, got {actual:?}"
            );
        }
    }

    /// RULE: a page size is held to the `@range` of the member it was asked at, both ends
    /// INCLUSIVE, and a refusal quotes that member's own bound — the instances listing's
    /// minimum being the one the service requires rather than the zero its shape publishes.
    ///
    /// The rows span the two page-size ranges this service's shapes declare, each at both of
    /// its bounds, one inside and one past each end.
    #[test]
    fn a_page_size_is_held_to_its_own_members_declared_range() {
        let rows: Vec<(&str, i32, PageSizeBounds, Result<usize, String>)> = vec![
            (
                "the smallest page a member declaring zero admits",
                0,
                DATA_INTEGRATION_FLOW_MAX_RESULTS,
                Ok(0),
            ),
            (
                "one below a member declaring zero",
                -1,
                DATA_INTEGRATION_FLOW_MAX_RESULTS,
                Err(one_violation_message(
                    MAX_RESULTS,
                    ViolationKind::MinValue("0".to_string()),
                )),
            ),
            (
                "a page of none asked of the instances listing, which serves none",
                0,
                INSTANCE_MAX_RESULTS,
                Err(one_violation_message(
                    MAX_RESULTS,
                    ViolationKind::MinValue(SMALLEST_INSTANCES_PAGE.to_string()),
                )),
            ),
            (
                "the smallest page a member declaring one admits",
                1,
                DATA_INTEGRATION_EVENT_MAX_RESULTS,
                Ok(1),
            ),
            (
                "one below a member declaring one",
                0,
                DATA_INTEGRATION_EVENT_MAX_RESULTS,
                Err(one_violation_message(
                    MAX_RESULTS,
                    ViolationKind::MinValue("1".to_string()),
                )),
            ),
            (
                "the largest page the maximum admits",
                20,
                DATA_LAKE_NAMESPACE_MAX_RESULTS,
                Ok(20),
            ),
            (
                "one past the maximum",
                21,
                DATA_LAKE_DATASET_MAX_RESULTS,
                Err(one_violation_message(
                    MAX_RESULTS,
                    ViolationKind::MaxValue("20".to_string()),
                )),
            ),
        ];
        for (case, max_results, bounds, expected) in rows {
            let actual = page_size(max_results, bounds);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the envelope counts the clauses it carries, and joins several with `; `.
    #[test]
    fn the_envelope_counts_the_clauses() {
        let one = violation("maxResults", ViolationKind::MaxValue("20".to_string()), Some("21"));
        let other = violation("nextToken", ViolationKind::MinLength(1), Some(""));
        for (case, violations, expected) in [
            ("no violation", vec![], None),
            (
                "one violation",
                vec![one.clone()],
                Some(
                    "1 validation error detected: Value at 'maxResults' failed to satisfy \
                     constraint: Member must have value less than or equal to 20"
                        .to_string(),
                ),
            ),
            (
                "two violations",
                vec![one, other],
                Some(
                    "2 validation errors detected: Value at 'maxResults' failed to satisfy \
                     constraint: Member must have value less than or equal to 20; Value at \
                     'nextToken' failed to satisfy constraint: Member must have length greater \
                     than or equal to 1"
                        .to_string(),
                ),
            ),
        ] {
            let actual = envelope(&violations);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
