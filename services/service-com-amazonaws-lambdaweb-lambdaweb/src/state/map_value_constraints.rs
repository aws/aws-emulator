// SPDX-License-Identifier: CC0-1.0

//! The constraints a MAP's VALUE member declares, applied by the handlers because no walk
//! ahead of them reports one.
//!
//! RULE: a map member's VALUE is a constrained leaf like any other — `Tags`'s value is
//! `@length(0..256)` with `@pattern("^[a-zA-Z0-9 _\\.:/=+\\-@]*$")` and
//! `EnvironmentVariables`'s is `@length(min: 1)` (source: `smithy_query(query="shape",
//! shape="Tags,EnvironmentVariables")`) — so a request carrying a value outside that shape is
//! refused with `ValidationException` and stores nothing. The validating walk reads a
//! collection's element constraints off the shape the member TARGETS, and both of these maps
//! declare them on the value MEMBER itself (its target is the unconstrained `String`), so the
//! walk reports nothing about one and the handler applies the value shape itself — the same
//! division as the one the KEY shapes are applied under ([`super::map_key_constraints`]), and
//! applied together with it on every write path that carries either map.
//!
//! What the refusal SAYS is the framework's own envelope and clause over the MAP MEMBER,
//! listing the value shape's whole declared set as what a value has to satisfy
//! (`::service_common::validation_message::map_value_set_requirement` nested in
//! `collection_clause`, the tree's one home for that sentence) — so a request refused for its
//! value reads like one refused for its key, and nothing of this service's own vocabulary is
//! invented for it.
//!
//! The two maps differ in ONE half of the clause, for the reason the key half differs: `Tags`
//! is an ordinary map, so the clause QUOTES the map the request carried, while
//! `EnvironmentVariables` is `@sensitive`, so its clause names the member and the requirement
//! and states NO value at all.
//!
//! The member PATH is the caller's, exactly as it is for a key: the same map arrives at `tags`
//! on one operation and at `revisionConfig.serviceConfig.environmentVariables` on another, so
//! every entry point takes the path the request spells.

use std::collections::HashMap;

use ::service_common::validation_message::{
    collection_clause, envelope_over, map_value_set_requirement, requirement,
};
use ::smithy_server_runtime::ViolationKind;

/// The shortest a tag VALUE may be: `@length(min: 0)` (source: `smithy_query(query="shape",
/// shape="Tags")`, its `value` member) — the empty string is a tag value.
const TAG_VALUE_MIN_LENGTH: i64 = 0;

/// The longest a tag VALUE may be: `@length(max: 256)` (same source).
const TAG_VALUE_MAX_LENGTH: i64 = 256;

/// The expression a tag VALUE has to match, as the MODEL writes it (same source). The clause
/// renders it the way this service renders every `@pattern` (`crate::service`), and the CHECK
/// below applies this alphabet.
const TAG_VALUE_PATTERN: &str = r"^[a-zA-Z0-9 _\.:/=+\-@]*$";

/// The characters a tag value admits beside the letters and digits, read off
/// [`TAG_VALUE_PATTERN`] — the same set the key pattern admits, which is why the two are read
/// off their own expressions rather than shared between them.
const TAG_VALUE_PUNCTUATION: [char; 9] = [' ', '_', '.', ':', '/', '=', '+', '-', '@'];

/// The shortest an `EnvironmentVariables` VALUE may be: `@length(min: 1)` (source:
/// `smithy_query(query="shape", shape="EnvironmentVariables")`, its `value` member). The shape
/// declares no maximum and no expression, so the clause states neither.
const ENVIRONMENT_VARIABLE_VALUE_MIN_LENGTH: i64 = 1;

/// Whether `value` is a value of the modelled `Tags` value shape: at most 256 characters of
/// letters, digits and the punctuation [`TAG_VALUE_PATTERN`] admits, the empty string
/// included.
#[must_use]
pub fn is_a_tag_value(value: &str) -> bool {
    let length = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    (TAG_VALUE_MIN_LENGTH..=TAG_VALUE_MAX_LENGTH).contains(&length)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || TAG_VALUE_PUNCTUATION.contains(&c))
}

/// Whether `value` is a value of the modelled `EnvironmentVariables` value shape: at least one
/// character, with no ceiling and no expression, because the shape declares none.
#[must_use]
pub fn is_an_environment_variable_value(value: &str) -> bool {
    let length = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    length >= ENVIRONMENT_VARIABLE_VALUE_MIN_LENGTH
}

/// Why the tag map a request carries at `member_path` may not be applied for one of its
/// VALUES, or `None` when every value of it is a value of the modelled value shape — an empty
/// map included.
///
/// ONE clause for the map member whatever value got it wrong and however many did, quoting the
/// map in KEY order: the built input's map carries no order of its own, so key order is the
/// only order a handler can state.
#[must_use]
pub fn tag_value_constraint_refusal(
    member_path: &str,
    tags: &HashMap<String, String>,
) -> Option<String> {
    if tags.values().all(|value| is_a_tag_value(value)) {
        return None;
    }
    let entries: Vec<(&str, String)> = tags
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect();
    let quoted = ::service_common::validation::rendered_map_in_key_order(&entries);
    let requirements = [
        requirement(ViolationKind::MaxLength(TAG_VALUE_MAX_LENGTH)),
        requirement(ViolationKind::MinLength(TAG_VALUE_MIN_LENGTH)),
        requirement(ViolationKind::Pattern(stated_pattern(TAG_VALUE_PATTERN))),
    ];
    Some(map_value_refusal(member_path, quoted.as_deref(), &requirements))
}

/// Why the environment-variable map a request carries at `member_path` may not be applied for
/// one of its VALUES, or `None` when every value of it is a value of the modelled value shape —
/// an empty map included.
///
/// The clause states NO value: the map is `@sensitive`, so neither the offending value nor the
/// name it arrived under is disclosed, and the requirement is the value shape's own — a length
/// FLOOR alone, because the shape declares nothing else.
#[must_use]
pub fn environment_variable_value_refusal(
    member_path: &str,
    variables: &HashMap<String, String>,
) -> Option<String> {
    if variables
        .values()
        .all(|value| is_an_environment_variable_value(value))
    {
        return None;
    }
    let requirements = [requirement(ViolationKind::MinLength(
        ENVIRONMENT_VARIABLE_VALUE_MIN_LENGTH,
    ))];
    Some(map_value_refusal(member_path, None, &requirements))
}

/// The whole refusal a map's VALUE shape earns: the framework's envelope over the clause
/// stated at the map MEMBER, nesting the value shape's declared set.
///
/// `quoted` is the map as the clause quotes it, and `None` states no value at all — the
/// `@sensitive` map, and a map whose rendering is past the largest value a clause quotes.
fn map_value_refusal(member_path: &str, quoted: Option<&str>, requirements: &[String]) -> String {
    let clause = collection_clause(
        member_path,
        quoted,
        &map_value_set_requirement(requirements),
    );
    envelope_over(std::slice::from_ref(&clause)).unwrap_or(clause)
}

/// The expression a clause of this service states for the model's `declared` one: the
/// rendering every `@pattern` of this service is quoted in
/// (`crate::service::stated_refusals::stated_expression`), so a value's requirement and a
/// key's cannot be written two ways.
fn stated_pattern(declared: &str) -> String {
    crate::service::stated_refusals::stated_expression(declared)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the quoted table: what it exercises, the member path the map arrived at,
    /// its entries, and the map as the clause quotes it.
    type Row<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>, String);

    /// One row of the withheld table: what it exercises, the member path and the entries.
    type WithheldRow<'a> = (&'a str, &'a str, Vec<(&'a str, &'a str)>);

    /// The map a row's entries make.
    fn map(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// RULE: a tag value outside the modelled value shape refuses the write, with the clause
    /// naming the map member, quoting the submitted map and listing the value shape's whole
    /// declared set.
    ///
    /// The rows span what the value shape generalises over: which part of it the value breaks
    /// (the alphabet, in ASCII and beyond it; the length ceiling, one past the bound), how many
    /// entries the map holds, and which member path carried it.
    #[test]
    fn a_tag_value_outside_the_value_shape_states_the_map_value_clause() {
        let at_the_ceiling = "v".repeat(256);
        let past_the_ceiling = "v".repeat(257);
        // (case, the member path, the entries, the map as the clause quotes it)
        let rows: Vec<Row<'_>> = vec![
            (
                "a value carrying a character outside the set",
                "tags",
                vec![("cost-centre", "out#side")],
                "{cost-centre=out#side}".to_string(),
            ),
            (
                "a value carrying a non-ASCII letter",
                "tags",
                vec![("cost", "coût")],
                "{cost=coût}".to_string(),
            ),
            (
                "a value one character past the length ceiling",
                "tags",
                vec![("k", past_the_ceiling.as_str())],
                format!("{{k={past_the_ceiling}}}"),
            ),
            (
                "an offending value beside well-formed ones, quoted in key order",
                "tags",
                vec![("team", "web"), ("cost", "no!"), ("env", "test")],
                "{cost=no!, env=test, team=web}".to_string(),
            ),
        ];
        for (case, member_path, entries, quoted) in rows {
            let refusal = tag_value_constraint_refusal(member_path, &map(&entries));
            let expected = format!(
                "1 validation error detected: Value '{quoted}' at '{member_path}' failed to \
                 satisfy constraint: Map value must satisfy constraint: [Member must have \
                 length less than or equal to 256, Member must have length greater than or \
                 equal to 0, Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9 _\\.:/=+\\-@]*]"
            );
            assert_eq!(
                refusal.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the map-value clause, got {refusal:?}"
            );
        }
        // The ceiling itself and the empty string are accepted, which is what makes the row
        // above a bound and the floor a floor.
        for (case, entries) in [
            ("no entries at all", Vec::new()),
            ("a value at the length ceiling", vec![("k", at_the_ceiling.as_str())]),
            ("an empty value, at the length floor", vec![("k", "")]),
            (
                "values carrying every admitted punctuation mark",
                vec![("k", "a b_c.d:e/f=g+h-i@j")],
            ),
        ] {
            let refusal = tag_value_constraint_refusal("tags", &map(&entries));
            assert_eq!(
                refusal, None,
                "case {case:?}: expected the map to be accepted, got {refusal:?}"
            );
        }
    }

    /// RULE: an environment-variable value outside the modelled value shape refuses the write,
    /// with a clause that names the member and the requirement and states NO value, because
    /// the map is `@sensitive`.
    ///
    /// The rows span what the value shape generalises over: the one constraint it declares (the
    /// length floor), how many entries the map holds, and which member path carried it.
    #[test]
    fn an_environment_variable_value_outside_the_value_shape_withholds_every_value() {
        // (case, the member path, the entries)
        let rows: Vec<WithheldRow<'_>> = vec![
            (
                "an empty value, under the length floor",
                "revisionConfig.serviceConfig.environmentVariables",
                vec![("GREETING", "")],
            ),
            (
                "an empty value on the revision create's own path",
                "serviceConfig.environmentVariables",
                vec![("GREETING", "")],
            ),
            (
                "an empty value beside a well-formed one",
                "revisionConfig.serviceConfig.environmentVariables",
                vec![("GREETING", "hello"), ("STAGE", "")],
            ),
        ];
        for (case, member_path, entries) in rows {
            let refusal = environment_variable_value_refusal(member_path, &map(&entries));
            let expected = format!(
                "1 validation error detected: Value at '{member_path}' failed to satisfy \
                 constraint: Map value must satisfy constraint: [Member must have length \
                 greater than or equal to 1]"
            );
            assert_eq!(
                refusal.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the value-free map-value clause, got {refusal:?}"
            );
            for (name, _) in &entries {
                assert!(
                    !refusal.as_deref().unwrap_or_default().contains(name),
                    "case {case:?}: a sensitive map's clause discloses no entry, got {refusal:?}"
                );
            }
        }
        for (case, entries) in [
            ("no entries at all", Vec::new()),
            ("a one-character value, at the floor", vec![("A", "v")]),
            (
                "values far past the floor, which declares no ceiling",
                vec![("A", "x".repeat(4096).as_str())],
            ),
        ] {
            let refusal = environment_variable_value_refusal(
                "revisionConfig.serviceConfig.environmentVariables",
                &map(&entries),
            );
            assert_eq!(
                refusal, None,
                "case {case:?}: expected the map to be accepted, got {refusal:?}"
            );
        }
    }
}
