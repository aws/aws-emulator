// SPDX-License-Identifier: CC0-1.0

//! How DMS states a request its model's own rules refused before any handler ran.
//!
//! The framework checks a request against the operation's schema first — a `@required`
//! member left out, a value outside a declared bound — and asks this service for the words
//! (`Service::override_refusal`). DMS answers every one of those refusals as a PARAMETER
//! VALUE it will not accept, so the code is the same one its handlers refuse a rejected
//! value with and the generic client-input code of another AWS dialect never reaches a
//! caller: a client branching on the code sees one code for "something about an argument is
//! wrong", whichever rule the argument broke.
//!
//! This module decides only what belongs to THIS service, and reaches the workspace's shared
//! wording for everything else ([`::service_common::validation_message`], the home for every
//! rendering AWS's constraint envelope carries):
//!
//! * the error code, which is [`super::INVALID_PARAMETER_VALUE_EXCEPTION`] where the shared
//!   entry points answer the generic one;
//! * the one sentence DMS words itself, for an argument longer than the maximum its shape
//!   declares ([`argument_too_long_message`]);
//! * which order an enumerated type's value set is stated in, whose DATA rows live beside
//!   this file ([`super::enum_value_sets`]) and whose matching is the shared
//!   [`in_stated_enum_order`];
//! * the collection a clause about a collection's ELEMENTS quotes, which no violation
//!   carries ([`quoted_collections`]).
//!
//! Everything else — the envelope, the member paths, every requirement sentence, the
//! grouping of an element's refusal onto the collection that carried it and the empty
//! collection a clause quotes — comes from that shared module, so no sentence of this
//! service can drift from the same sentence of another.

use std::collections::BTreeMap;

use ::service_common::validation::{list_of_element, rendered_list, SubmittedEcho};
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, element_set_requirement, in_stated_enum_order,
    quoting_an_empty_submitted_collection, requirement, stated_length, submitted_collection,
};
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// What DMS answers an argument whose value is longer than the maximum its shape declares.
///
/// Fixed text — "The parameter value ", " is not valid for argument ", " due to its length "
/// and " exceeds " — around three variable parts, all of which come from the request and the
/// rule it broke: the value the caller sent, the argument that carried it as the MODEL
/// spells it (PascalCase, not the lowerCamel a wire member is read under), the length that
/// value has, and the maximum the argument's shape declares.
pub(crate) fn argument_too_long_message(
    value: &str,
    argument: &str,
    length: usize,
    maximum: usize,
) -> String {
    format!(
        "The parameter value {value} is not valid for argument {argument} due to its length \
         {length} exceeds {maximum}."
    )
}

/// How DMS states `refusal`, or `None` to keep the framework's own code and wording — an
/// authentication refusal, and a constraint refusal with nothing to state.
pub(crate) fn stated(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The per-argument sentence names ONE argument, so a request that broke more than one
    // rule is stated in the envelope, which carries a clause for each.
    if let [only] = violations.as_slice() {
        if let Some(sentence) = too_long_message(only) {
            return Some(answered(sentence));
        }
    }
    let stated: Vec<Violation> = violations.iter().map(as_dms_states_it).collect();
    let quoted = quoted_collections(&stated);
    let sets = element_sets(&stated);
    let grouped = aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(stated),
        // DMS has no recorded wording of its own for a `@pattern` requirement, so the
        // expression is quoted back as the model writes it, which is what the framework's
        // own clause does.
        |pattern: &str| pattern.to_string(),
        |collection| quoted.get(collection).cloned(),
        |collection| sets.get(collection).cloned(),
    )?;
    Some(answered(grouped.message))
}

/// `message` under the code DMS answers a refused argument with.
fn answered(message: String) -> Refused {
    Refused {
        code: super::INVALID_PARAMETER_VALUE_EXCEPTION.to_string(),
        message,
    }
}

/// `violation` with the two values DMS states differently from the framework re-stated, and
/// nothing else touched: an enumerated type's value set listed in the order this service
/// states that set in ([`super::enum_value_sets::STATED_ENUM_VALUE_SETS`]), and an EMPTY
/// collection quoted by the value the request sent rather than by the size the boundary
/// renders it under.
fn as_dms_states_it(violation: &Violation) -> Violation {
    quoting_an_empty_submitted_collection(in_stated_enum_order(
        violation,
        super::enum_value_sets::STATED_ENUM_VALUE_SETS,
    ))
}

/// The collection each clause stated at a COLLECTION member quotes, keyed by that member.
///
/// A rule an ELEMENT broke is a verdict on the collection that carried it, and the clause
/// quotes that collection — which no violation carries: a violation names one element. What
/// is in reach of this seam is the elements the refusal NAMED, rendered the way AWS renders
/// a list ([`rendered_list`]), so a collection every element of which was refused is quoted
/// exactly and one holding elements that passed is quoted by the refused ones alone. Quoting
/// the value the member HELD takes the request, which `Service::override_refusal` is never
/// handed; the workspace's path to it is a per-operation layer
/// (`::service_common::submitted_collections`), which this service does not serve.
///
/// A value the boundary WITHHELD (a `@sensitive` element's) is not quoted at all: the clause
/// then names the collection and the requirement alone.
fn quoted_collections(violations: &[Violation]) -> BTreeMap<String, String> {
    let mut named: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for violation in violations {
        let Some(collection) = list_of_element(&violation.path) else {
            continue;
        };
        if violation.sensitive {
            continue;
        }
        let Some(value) = violation.value.clone() else {
            continue;
        };
        named.entry(collection.to_string()).or_default().push(value);
    }
    named
        .into_iter()
        .map(|(collection, elements)| {
            let quoted: Vec<&str> = elements.iter().map(String::as_str).collect();
            (collection, rendered_list(&quoted))
        })
        .collect()
}

/// The requirement each clause stated at a COLLECTION member nests, keyed by that member.
///
/// AWS states the requirement an element broke inside the collection's own clause
/// ([`element_set_requirement`]), over the element shape's requirement sentences
/// ([`requirement`], the framework's own). The set stated here is the requirements the
/// refusal REPORTED, deduplicated and in the order it reported them, since a violation
/// carries the rules an element broke and not every rule the element shape declares.
fn element_sets(violations: &[Violation]) -> BTreeMap<String, String> {
    let mut named: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for violation in violations {
        let Some(collection) = list_of_element(&violation.path) else {
            continue;
        };
        let stated = requirement(violation.kind.clone());
        let requirements = named.entry(collection.to_string()).or_default();
        if !requirements.contains(&stated) {
            requirements.push(stated);
        }
    }
    named
        .into_iter()
        .map(|(collection, requirements)| (collection, element_set_requirement(&requirements)))
        .collect()
}

/// DMS's per-argument sentence for a value past its maximum length, or `None` when this
/// violation is not one of those.
///
/// Four things have to hold for the sentence to be statable, and each is a fact the
/// sentence itself needs:
///
/// * the rule broken is a maximum LENGTH — every other rule is stated in the envelope;
/// * the refused value is one the boundary states, which a `@sensitive` member's is not;
/// * that value is the argument's own and not a COLLECTION the boundary reports by its size
///   ([`submitted_collection`]), which is a count rather than a value to quote;
/// * the length the check COUNTED is one something at hand measures
///   ([`stated_length`], the workspace's one reading of it). It is `None` for a value the
///   framework elided into the clause at a ceiling of its own, so the sentence is declined
///   rather than stating a length nothing counted, and the envelope states that refusal; the
///   whole submitted value takes the request, which this seam is never handed
///   (`::service_common::quoted_refusals` is the workspace's path to it).
fn too_long_message(violation: &Violation) -> Option<String> {
    let ViolationKind::MaxLength(maximum) = violation.kind else {
        return None;
    };
    if violation.sensitive || submitted_collection(violation).is_some() {
        return None;
    }
    let value = violation.value.as_deref()?;
    let length = stated_length(violation, &SubmittedEcho::Unrendered)?;
    let maximum = usize::try_from(maximum).ok()?;
    if length <= maximum {
        return None;
    }
    let argument = argument_name(&violation.path)?;
    Some(argument_too_long_message(value, &argument, length, maximum))
}

/// The argument a refusal names, as the model spells the member the boundary read under
/// `path`: its first character upper-cased, since a wire member is read under the
/// lowerCamel of the model's name.
///
/// `None` for a path that names no top-level argument of the request — a member nested in a
/// structure, a list or a map, which the request carries no argument of its own for — so
/// such a refusal is stated in the envelope, where the path locates it exactly.
fn argument_name(path: &str) -> Option<String> {
    if path.contains('.') {
        return None;
    }
    let mut characters = path.chars();
    let first = characters.next()?;
    Some(first.to_uppercase().chain(characters).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` on `path`, carrying `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// The message DMS states for `violations`, which every case below reads.
    fn message(violations: Vec<Violation>) -> Option<String> {
        stated(&Refusal::Invalid(violations)).map(|refused| refused.message)
    }

    /// The code every stated refusal carries.
    fn code(violations: Vec<Violation>) -> Option<String> {
        stated(&Refusal::Invalid(violations)).map(|refused| refused.code)
    }

    /// An argument past the maximum length its shape declares is stated in DMS's own
    /// sentence, naming the argument as the model spells it and the value's own length —
    /// whichever argument, whatever the maximum, and however far past it the value is.
    #[test]
    fn an_argument_past_its_maximum_length_is_stated_per_argument() {
        // `(case, path, maximum, value length, argument)`. The maxima are the ones the
        // model declares for the members: `MigrationProjectIdentifier` 0..255
        // (`smithy_query(query="shape",shape="MigrationProjectIdentifier")`), and a
        // smaller one to show the sentence states the bound it was given.
        for (case, path, maximum, length, argument) in [
            (
                "one character past the maximum",
                "migrationProjectIdentifier",
                255,
                256,
                "MigrationProjectIdentifier",
            ),
            (
                "another argument, with another maximum",
                "replicationTaskIdentifier",
                16,
                17,
                "ReplicationTaskIdentifier",
            ),
            (
                "an argument already spelled with a leading capital",
                "Marker",
                1,
                2,
                "Marker",
            ),
        ] {
            let value = "x".repeat(length);
            let stated = message(vec![violation(
                path,
                ViolationKind::MaxLength(maximum),
                Some(&value),
            )]);
            // The sentence itself, spelled here rather than read off the implementation.
            let expected = format!(
                "The parameter value {value} is not valid for argument {argument} due to its \
                 length {length} exceeds {maximum}."
            );
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// Every other broken rule is stated in AWS's constraint envelope, which is where a
    /// refusal that names no one argument value can state what it found: a missing member,
    /// a minimum length, a range, a pattern, a collection past its element-count bound, a
    /// value the boundary withheld, a nested member, and more than one violation at once.
    #[test]
    fn every_other_broken_rule_is_stated_in_the_constraint_envelope() {
        let rows: Vec<(&str, Vec<Violation>, String)> = vec![
            (
                "a required member left out",
                vec![violation(
                    "conversionConfiguration",
                    ViolationKind::MissingRequiredMember,
                    None,
                )],
                "1 validation error detected: Value null at 'conversionConfiguration' failed \
                 to satisfy constraint: Member must not be null"
                    .to_string(),
            ),
            (
                "a value under the minimum length",
                vec![violation(
                    "replicationTaskIdentifier",
                    ViolationKind::MinLength(1),
                    Some(""),
                )],
                "1 validation error detected: Value '' at 'replicationTaskIdentifier' failed \
                 to satisfy constraint: Member must have length greater than or equal to 1"
                    .to_string(),
            ),
            (
                "a value outside a declared range",
                vec![violation(
                    "maxRecords",
                    ViolationKind::MaxValue("100".to_string()),
                    Some("1000"),
                )],
                "1 validation error detected: Value '1000' at 'maxRecords' failed to satisfy \
                 constraint: Member must have value less than or equal to 100"
                    .to_string(),
            ),
            (
                "a value outside a declared pattern",
                vec![violation(
                    "resourceIdentifier",
                    ViolationKind::Pattern("^[a-z]+$".to_string()),
                    Some("NOT-LOWER"),
                )],
                "1 validation error detected: Value 'NOT-LOWER' at 'resourceIdentifier' \
                 failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: ^[a-z]+$"
                    .to_string(),
            ),
            (
                // The element COUNT a collection broke its bound with is not a value to
                // quote, so the clause states the count and no per-argument sentence is
                // stated for it.
                "a list past its element-count bound",
                vec![violation(
                    "assessmentReportTypes",
                    ViolationKind::MaxLength(2),
                    Some("3 items"),
                )],
                "1 validation error detected: Value at 'assessmentReportTypes' failed to \
                 satisfy constraint: Member must have length less than or equal to 2"
                    .to_string(),
            ),
            (
                "a member nested inside a list element",
                vec![violation(
                    "sourceDataProviderDescriptors.1.member.dataProviderIdentifier",
                    ViolationKind::MaxLength(4),
                    Some("longer-than-four"),
                )],
                "1 validation error detected: Value 'longer-than-four' at \
                 'sourceDataProviderDescriptors.1.member.dataProviderIdentifier' failed to \
                 satisfy constraint: Member must have length less than or equal to 4"
                    .to_string(),
            ),
            (
                // A value the walk withheld leaves nothing to quote, so the clause names
                // the member and the requirement alone.
                "a value the boundary withheld",
                vec![Violation {
                    path: "migrationProjectIdentifier".to_string(),
                    kind: ViolationKind::MaxLength(255),
                    value: None,
                    sensitive: true,
                }],
                "1 validation error detected: Value at 'migrationProjectIdentifier' failed \
                 to satisfy constraint: Member must have length less than or equal to 255"
                    .to_string(),
            ),
            (
                "two broken rules at once",
                vec![
                    violation(
                        "migrationProjectIdentifier",
                        ViolationKind::MaxLength(8),
                        Some("far-too-long"),
                    ),
                    violation("selectionRules", ViolationKind::MissingRequiredMember, None),
                ],
                "2 validation errors detected: Value 'far-too-long' at \
                 'migrationProjectIdentifier' failed to satisfy constraint: Member must have \
                 length less than or equal to 8; Value null at 'selectionRules' failed to \
                 satisfy constraint: Member must not be null"
                    .to_string(),
            ),
        ];
        for (case, violations, expected) in rows {
            let stated = message(violations);
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// An out-of-set enum member keeps the envelope, with the admitted values listed in the
    /// order this service states that enum's set in rather than the order they were
    /// presented in.
    #[test]
    fn an_out_of_set_enum_member_states_the_services_own_order() {
        let presented: Vec<String> = ["SOURCE", "TARGET"]
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        let stated = message(vec![violation(
            "origin",
            ViolationKind::EnumValue(presented),
            Some("BOTH"),
        )]);
        let expected = "1 validation error detected: Value 'BOTH' at 'origin' failed to satisfy \
                        constraint: Member must satisfy enum value set: [TARGET, SOURCE]";
        assert_eq!(
            stated.as_deref(),
            Some(expected),
            "case \"an Origin outside the set\": expected {expected:?}, got {stated:?}"
        );
    }

    /// An EMPTY collection is quoted by the value the request sent — an empty list by `[]`
    /// and an empty map by `{}` — rather than by the size the boundary reports it under,
    /// whichever bound it broke and whichever member carried it.
    #[test]
    fn an_empty_collection_is_quoted_by_the_value_the_request_sent() {
        for (case, path, kind, reported, quoted, bound) in [
            (
                "an empty list under its element-count bound",
                "assessmentReportTypes",
                ViolationKind::MinLength(1),
                "0 items",
                "[]",
                1,
            ),
            (
                "an empty list where two elements are required",
                "subnetIds",
                ViolationKind::MinLength(2),
                "0 items",
                "[]",
                2,
            ),
            (
                "an empty map where one entry is required",
                "settings",
                ViolationKind::MinLength(1),
                "0 entries",
                "{}",
                1,
            ),
        ] {
            let stated = message(vec![violation(path, kind, Some(reported))]);
            let expected = format!(
                "1 validation error detected: Value '{quoted}' at '{path}' failed to satisfy \
                 constraint: Member must have length greater than or equal to {bound}"
            );
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// A rule an ELEMENT of a collection broke is stated on the collection that carried it:
    /// the collection is the argument at fault, quoted by the elements the refusal names,
    /// and the element's own requirement is nested inside the clause. Every element of one
    /// collection is gathered into that collection's one clause.
    #[test]
    fn a_rule_an_element_broke_is_stated_on_the_collection_that_carried_it() {
        // The enum the model types the elements as
        // (`smithy_query(query="shape",shape="AssessmentReportType")` -> ["pdf", "csv"]),
        // whose set DMS states in its own order ([`super::super::enum_value_sets`]).
        let report_types: Vec<String> = ["pdf", "csv"]
            .iter()
            .map(|value| (*value).to_string())
            .collect();
        let element = |position: usize, value: &str| {
            violation(
                &format!("assessmentReportTypes.{position}.member"),
                ViolationKind::EnumValue(report_types.clone()),
                Some(value),
            )
        };
        for (case, violations, quoted) in [
            ("one refused element", vec![element(1, "html")], "html"),
            (
                "two refused elements of the one collection",
                vec![element(1, "html"), element(2, "docx")],
                "html, docx",
            ),
        ] {
            let stated = message(violations);
            let expected = format!(
                "1 validation error detected: Value '[{quoted}]' at 'assessmentReportTypes' \
                 failed to satisfy constraint: Member must satisfy constraint: [Member must \
                 satisfy enum value set: [csv, pdf]]"
            );
            assert_eq!(
                stated.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }

        // An element beside an argument of the request's own: two refused arguments, each
        // in its own clause, in the order the boundary named them.
        let stated = message(vec![
            element(1, "html"),
            violation("selectionRules", ViolationKind::MissingRequiredMember, None),
        ]);
        let expected = "2 validation errors detected: Value '[html]' at \
                        'assessmentReportTypes' failed to satisfy constraint: Member must \
                        satisfy constraint: [Member must satisfy enum value set: [csv, pdf]]; \
                        Value null at 'selectionRules' failed to satisfy constraint: Member \
                        must not be null";
        assert_eq!(
            stated.as_deref(),
            Some(expected),
            "case \"an element beside an argument of its own\": expected {expected:?}, got \
             {stated:?}"
        );
    }

    /// Every stated refusal carries the code DMS answers a refused argument with, whichever
    /// rule was broken — and nothing refused leaves nothing to state, so the framework's own
    /// code and wording stand.
    #[test]
    fn every_stated_refusal_carries_the_parameter_value_code() {
        for (case, violations) in [
            (
                "an argument past its maximum length",
                vec![violation(
                    "migrationProjectIdentifier",
                    ViolationKind::MaxLength(8),
                    Some("far-too-long"),
                )],
            ),
            (
                "a required member left out",
                vec![violation(
                    "selectionRules",
                    ViolationKind::MissingRequiredMember,
                    None,
                )],
            ),
            (
                "an element outside its enum's set",
                vec![violation(
                    "assessmentReportTypes.1.member",
                    ViolationKind::EnumValue(vec!["pdf".to_string(), "csv".to_string()]),
                    Some("html"),
                )],
            ),
        ] {
            let answered = code(violations);
            assert_eq!(
                answered.as_deref(),
                Some(super::super::INVALID_PARAMETER_VALUE_EXCEPTION),
                "case {case:?}: expected the parameter-value code, got {answered:?}"
            );
        }
        assert_eq!(
            stated(&Refusal::Invalid(Vec::new())).map(|refused| refused.message),
            None,
            "case \"no violation\": expected nothing stated"
        );
    }
}
