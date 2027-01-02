// SPDX-License-Identifier: CC0-1.0

//! What a TAG a request names has to satisfy — and what it does not.
//!
//! `UntagResourceRequest$tagKeys` carries the sibling `TagKeyList` (`len 0..50` over a member
//! targeting the same `String128`), of which Device Advisor decides a request by the KEY's own
//! bounds alone: it serves an untag naming MORE keys than that list's published maximum
//! ([`tag_keys_violation`]), because removing keys cannot grow the resource past the quota
//! below.
//!
//! `CreateSuiteDefinitionRequest$tags` and `TagResourceRequest$tags` both carry a `TagMap`
//! whose key targets `String128` (`len 1..128`) and whose value targets `String256`
//! (`len 1..256`), with the map itself `len 0..50`
//! (`smithy_query(query="shape",shape="TagMap,String128,String256",model_path="services/service-com-amazonaws-iotdeviceadvisor-iotsenateservice/smithy-model/com-amazonaws-iotdeviceadvisor-iotsenateservice.json")`).
//!
//! Of those bounds Device Advisor decides a request by the CEILINGS and by the size of the
//! set: a key longer than its shape admits, a value longer than its shape admits, and a set
//! past the per-resource tag quota are each refused. The FLOORS it does not apply — an empty
//! tag value is accepted and stored, where `String256`'s `min 1` would refuse it — so the
//! member carries `skip_validation` in `crate::ops::types` and the rules the service does
//! apply live here, once, for both operations that accept a tag map.
//!
//! The KEY is also the one constraint class no walk ahead of a handler can reach: a map's
//! key is written against the map member's own schema and becomes the PATH SEGMENT of the
//! entry's value rather than a constrained leaf of its own
//! (`vendor/smithy-schema-server/src/constraints.rs`), so the handler that accepts the map
//! is the only place a rule on a key can be applied at all.
//!
//! A constraint either half of the map broke is a property of the KEY or the VALUE shape
//! rather than of one entry, so each is stated as ONE clause at the MAP MEMBER, quoting the
//! map the request carried and naming the whole set that shape declares — which is what
//! Device Advisor's own recorded refusals carry, and why a map with several offending entries
//! earns one counted finding per offending SHAPE rather than one per entry.
//!
//! The member that clause NAMES, and the class the refusal travels in, are the resource-tagging
//! layer's rather than the serving operation's ([`TAG_MAP_MEMBER`], [`tag_set_refusal`]): that
//! layer decides the tag set of a request before the operation sees it, so what a client reads
//! is its parameter name and its error class, not the member the model binds the map to.
//!
//! Neither the CHECK nor the WORDING is this crate's own: the sentence a requirement is
//! stated in, the bracketed lists a map-key and a map-value clause carry it as, the clause
//! itself and the envelope counting them are `service-common`'s
//! ([`::service_common::validation_message`]), so a refusal made here reads exactly like one
//! the request boundary would have made — except that the map is quoted WHOLE rather than
//! elided with an entry count, which is text the service never sends.

use std::collections::BTreeMap;

use ::service_common::validation_message::{
    collection_clause, element_set_requirement, envelope_over, map_key_clause_quoting,
    map_value_set_requirement, requirement,
};
use ::smithy_server_runtime::ViolationKind;

/// The member a request's tag map is reported at in a refusal: the name the resource-tagging
/// layer in front of this service gives the tags a call ADDS, which is not the wire member
/// name `tags` the model binds the map to — the layer decides the tag set and words the
/// refusal ([`tag_set_refusal`]), so the member it names is the layer's parameter and not the
/// serving operation's. The same name whether the call MERGES the tags into a resource that
/// exists or CREATES one carrying them, because to that layer both are tags being added.
pub const TAG_MAP_MEMBER: &str = "addedTags";

/// The shortest a tag KEY may be — `TagMap`'s key targets `String128`, `len 1..128`.
pub const MIN_TAG_KEY_LENGTH: i64 = 1;

/// The longest a tag KEY may be. See [`MIN_TAG_KEY_LENGTH`].
pub const MAX_TAG_KEY_LENGTH: i64 = 128;

/// The shortest a tag VALUE may be, as the resource-tagging layer states that window: ZERO.
///
/// `String256`, the shape `TagMap`'s value targets, publishes `len 1..256`, and its floor is
/// the half of that shape this service does not APPLY — an empty tag value is accepted and
/// stored ([`tag_violation`]) — because the layer that decides a tag set holds a value to a
/// window of its own, open at the bottom. So the clause that states the window states the
/// layer's floor: what a caller is told a value must satisfy is what the service actually
/// holds one to.
pub const MIN_TAG_VALUE_LENGTH: i64 = 0;

/// The longest a tag VALUE may be — the ceiling `String256` publishes, which the layer's
/// window shares. See [`MIN_TAG_VALUE_LENGTH`].
pub const MAX_TAG_VALUE_LENGTH: i64 = 256;

/// How many entries one refusal states a clause about.
///
/// A clause about a value quotes the value it refused, so a refusal that named every entry
/// of an arbitrarily large request would let one request size the response answering it. The
/// most entries a caller can usefully be told about is the most a resource may hold
/// ([`super::MAX_TAGS_PER_RESOURCE`]): a request naming more than that cannot be served
/// whatever its entries say.
const MAX_STATED_ENTRIES: usize = super::MAX_TAGS_PER_RESOURCE;

/// The refusal the tag set `tags` earns, or `None` when every entry of it satisfies what
/// this service holds a tag to.
///
/// `member` is the member the operation reports its map under ([`TAG_MAP_MEMBER`]). Two
/// classes, in one envelope, counted the way the request boundary counts its own findings:
///
/// * the map's KEYS, stated as ONE clause at the member — the constraint belongs to the
///   key's shape rather than to one entry, so the clause quotes the map (in key order, and
///   only while its rendering is inside the largest value a clause quotes) and states the
///   whole constraint a key has to satisfy;
/// * the map's VALUES, stated the same way and for the same reason: the constraint belongs to
///   the VALUE shape, so one clause at the member quotes the map and states the whole set a
///   value has to satisfy, however many entries of the one map broke it.
///
/// Every length is counted in CHARACTERS, as a `@length` is everywhere in this emulator, so
/// a bound in characters is not a bound in bytes. The entries are walked in KEY order: a map
/// reaches a handler unordered, so that is the one order derivable from the entries
/// themselves, which is what gives one request exactly one refusal text.
pub fn tag_violation(member: &str, tags: &BTreeMap<String, String>) -> Option<String> {
    let characters = |value: &str| i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    let mut clauses: Vec<String> = Vec::new();
    // The map a clause quotes, in key order and only while its rendering is inside the
    // largest value a clause quotes; built once, because both clauses quote the same map.
    let quoted = || {
        let entries: Vec<(&str, String)> = tags
            .iter()
            .take(MAX_STATED_ENTRIES)
            .map(|(key, value)| (key.as_str(), value.clone()))
            .collect();
        ::service_common::validation::rendered_map_in_key_order(&entries)
    };

    let key_outside = |key: &String| {
        !(MIN_TAG_KEY_LENGTH..=MAX_TAG_KEY_LENGTH).contains(&characters(key))
    };
    if tags.keys().any(key_outside) {
        clauses.push(map_key_clause_quoting(
            member,
            quoted().as_deref(),
            MIN_TAG_KEY_LENGTH,
            MAX_TAG_KEY_LENGTH,
            // `String128` carries no `@pattern`, so the list names the two bounds and
            // nothing more.
            None,
        ));
    }

    if tags.values().any(|value| characters(value) > MAX_TAG_VALUE_LENGTH) {
        clauses.push(collection_clause(
            member,
            quoted().as_deref(),
            // `String256` carries no `@pattern` either, so the nested set is the two bounds
            // its `@length` declares, the ceiling first.
            &map_value_set_requirement(&[
                requirement(ViolationKind::MaxLength(MAX_TAG_VALUE_LENGTH)),
                requirement(ViolationKind::MinLength(MIN_TAG_VALUE_LENGTH)),
            ]),
        ));
    }

    envelope_over(&clauses).map(super::bounded_message)
}

/// The member an untag reports the keys it removes at: the name that same layer gives the
/// keys a call REMOVES, the sibling of [`TAG_MAP_MEMBER`] and no member of this model either.
pub const TAG_KEYS_MEMBER: &str = "removedTagKeys";

/// The refusal the key list `keys` earns, or `None` when every key of it satisfies what this
/// service holds a tag key to.
///
/// `member` is the member the operation reports its list under ([`TAG_KEYS_MEMBER`]). Of the
/// bounds `TagKeyList` publishes (`len 0..50` over a member targeting `String128`,
/// `len 1..128`) Device Advisor decides a request by the KEY's bounds alone: a key outside the
/// length its own shape admits is refused, while HOW MANY keys the request names is not
/// bounded — removal cannot grow the resource past its tag quota, so a request naming more
/// keys than the list's published maximum is served and removes every key it names. That is
/// recorded behaviour, and it is why the member carries `skip_validation` in
/// `crate::ops::types::untag_resource_types`.
///
/// The clause is the grouped one the boundary walk would have stated for an element
/// constraint: the list quoted at the member, followed by the whole set a key has to satisfy
/// ([`::service_common::validation_message::element_set_requirement`]), so a refusal made here
/// reads exactly like one the request boundary would have made. Only the first
/// [`MAX_STATED_ENTRIES`] keys are quoted, so one request cannot size the message answering
/// it. Every length is counted in CHARACTERS, as a `@length` is everywhere in this emulator.
pub fn tag_keys_violation(member: &str, keys: &[String]) -> Option<String> {
    let characters = |value: &str| i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    let outside = |key: &String| {
        !(MIN_TAG_KEY_LENGTH..=MAX_TAG_KEY_LENGTH).contains(&characters(key))
    };
    if !keys.iter().any(outside) {
        return None;
    }
    let stated: Vec<&str> = keys
        .iter()
        .take(MAX_STATED_ENTRIES)
        .map(String::as_str)
        .collect();
    let clause = collection_clause(
        member,
        Some(&::service_common::validation::rendered_list(&stated)),
        &element_set_requirement(&[
            requirement(ViolationKind::MaxLength(MAX_TAG_KEY_LENGTH)),
            requirement(ViolationKind::MinLength(MIN_TAG_KEY_LENGTH)),
        ]),
    );
    envelope_over(&[clause]).map(super::bounded_message)
}

/// The sentence a tag set past the per-resource tag quota is refused with.
///
/// Entirely FIXED text whose one variable part is the quota itself
/// ([`super::MAX_TAGS_PER_RESOURCE`]): it states the condition — the set the call would
/// LEAVE the resource holding, not the number of entries this one request carried — and
/// interpolates nothing from the request, so the same sentence answers a call naming one
/// entry too many and one naming a thousand.
pub fn tag_quota_message() -> String {
    format!(
        "The resultant tag set must not have more than {} user tags.",
        super::MAX_TAGS_PER_RESOURCE
    )
}

/// The refusal a violation of the TAG SET a request carries is answered with: the class of
/// the resource-tagging layer that sits in FRONT of this service's operations, carrying
/// `message` — the sentence this service words that class in.
///
/// The layer is the one several AWS services share behind `/tags/{resourceArn}`
/// ([`::service_common::tagging_refusal`]), and it decides the tag set of a request before the
/// serving operation sees it: the per-resource quota and the bounds a key and a value are held
/// to are its rules, so its own class — HTTP 400 `BadRequestException`, which no model
/// declares — is what a client branches on, not the error shape the serving operation models.
/// Every other refusal of those operations, the resource lookup included, stays the
/// operation's own.
///
/// One definition for the whole service, so every operation that accepts a tag set answers a
/// violation of it alike, and the sentence goes out bounded as every message of this crate
/// does ([`super::bounded_message`]).
pub fn tag_set_refusal(message: String) -> ::service_common::tagging_refusal::TaggingRefusal {
    ::service_common::tagging_refusal::TaggingRefusal::reporting(
        &::service_common::tagging_refusal::TAG_BAD_REQUEST,
        super::bounded_message(message),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tag map in key order, for the rows below.
    fn tags(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    /// The requirement a map-key clause of this service states.
    const KEY_REQUIREMENT: &str = "at 'addedTags' failed to satisfy constraint: Map keys must \
                                   satisfy constraint: [Member must have length less than or \
                                   equal to 128, Member must have length greater than or \
                                   equal to 1]";

    /// The requirement a map-value clause of this service states, at the same member and
    /// naming the whole window the layer holds a value to.
    const VALUE_REQUIREMENT: &str = "at 'addedTags' failed to satisfy constraint: Map value \
                                     must satisfy constraint: [Member must have length less \
                                     than or equal to 256, Member must have length greater \
                                     than or equal to 0]";

    /// RULE: a tag is judged by the CEILINGS its shapes publish and not by their floors —
    /// over keys and values at both bounds, one past each, multi-byte characters at a bound
    /// (a `@length` counts characters), and an empty value, which `String256`'s minimum
    /// would refuse and this service serves.
    #[test]
    fn a_tag_is_judged_by_the_published_ceilings_and_not_by_the_floors() {
        let max_key = usize::try_from(MAX_TAG_KEY_LENGTH).expect("the bound is a usable length");
        let max_value =
            usize::try_from(MAX_TAG_VALUE_LENGTH).expect("the bound is a usable length");
        // (case, the entries, the clause the refusal has to state, if any)
        let rows: Vec<(&str, BTreeMap<String, String>, Option<&str>)> = vec![
            ("no tags at all", tags(&[]), None),
            ("a key at the minimum length", tags(&[("k", "v")]), None),
            ("a key at the maximum length", tags(&[(&"k".repeat(max_key), "v")]), None),
            (
                "a multi-byte key at the maximum length",
                tags(&[(&"é".repeat(max_key), "v")]),
                None,
            ),
            (
                "a key one past the maximum",
                tags(&[(&"k".repeat(max_key + 1), "v")]),
                Some(KEY_REQUIREMENT),
            ),
            ("an empty key", tags(&[("", "v")]), Some(KEY_REQUIREMENT)),
            ("a value at the maximum length", tags(&[("env", &"v".repeat(max_value))]), None),
            (
                "a multi-byte value at the maximum length",
                tags(&[("env", &"é".repeat(max_value))]),
                None,
            ),
            ("an empty value, below the published minimum", tags(&[("env", "")]), None),
            (
                "a value one past the maximum",
                tags(&[("env", &"v".repeat(max_value + 1))]),
                Some(VALUE_REQUIREMENT),
            ),
            (
                "two values past the maximum, which is one offending shape",
                tags(&[
                    ("env", &"v".repeat(max_value + 1)),
                    ("tier", &"t".repeat(max_value + 2)),
                ]),
                Some(VALUE_REQUIREMENT),
            ),
        ];

        for (case, entries, expected) in rows {
            let violation = tag_violation(TAG_MAP_MEMBER, &entries);
            match expected {
                None => assert!(
                    violation.is_none(),
                    "case {case:?}: expected the set to be served, got {violation:?}"
                ),
                Some(clause) => {
                    let message = violation.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the set to be refused")
                    });
                    assert!(
                        message.contains(clause),
                        "case {case:?}: the refusal must state {clause:?}, got {message:?}"
                    );
                    assert!(
                        message.starts_with("1 validation error detected: "),
                        "case {case:?}: one fault is one counted finding, got {message:?}"
                    );
                    assert!(
                        message.chars().count() <= super::super::MAX_MESSAGE_LENGTH,
                        "case {case:?}: a refusal must fit the member it travels in, got {} \
                         characters",
                        message.chars().count()
                    );
                }
            }
        }
    }

    /// RULE: a tag KEY LIST is judged by the key's own length bounds and not by how many keys
    /// it names — over lists at the published maximum, one past it and far past it, and over
    /// keys at both bounds and one past each.
    #[test]
    fn a_key_list_is_judged_by_the_key_and_not_by_how_many_keys_it_names() {
        let max_key = usize::try_from(MAX_TAG_KEY_LENGTH).expect("the bound is a usable length");
        let many = |count: usize| -> Vec<String> {
            (0..count).map(|index| format!("key-{index}")).collect()
        };
        // (case, the keys, whether the list is refused)
        let rows: Vec<(String, Vec<String>, bool)> = vec![
            ("no keys at all".to_string(), Vec::new(), false),
            ("one key".to_string(), many(1), false),
            (
                format!(
                    "{} keys, the maximum the list publishes",
                    super::super::MAX_TAGS_PER_RESOURCE
                ),
                many(super::super::MAX_TAGS_PER_RESOURCE),
                false,
            ),
            (
                "one key past the list's published maximum".to_string(),
                many(super::super::MAX_TAGS_PER_RESOURCE + 1),
                false,
            ),
            (
                "far past the list's published maximum".to_string(),
                many(super::super::MAX_TAGS_PER_RESOURCE * 10),
                false,
            ),
            ("a key at the maximum length".to_string(), vec!["k".repeat(max_key)], false),
            (
                "a key one past the maximum length".to_string(),
                vec!["k".repeat(max_key + 1)],
                true,
            ),
            ("an empty key".to_string(), vec![String::new()], true),
            (
                "an over-long key beside keys the shape admits".to_string(),
                vec!["env".to_string(), "k".repeat(max_key + 1)],
                true,
            ),
        ];

        for (case, keys, refused) in rows {
            let violation = tag_keys_violation(TAG_KEYS_MEMBER, &keys);
            if !refused {
                assert!(
                    violation.is_none(),
                    "case {case:?}: expected the list to be served, got {violation:?}"
                );
                continue;
            }
            let message = violation
                .unwrap_or_else(|| panic!("case {case:?}: expected the list to be refused"));
            assert!(
                message.contains(
                    "at 'removedTagKeys' failed to satisfy constraint: Member must satisfy \
                     constraint: [Member must have length less than or equal to 128, Member \
                     must have length greater than or equal to 1]"
                ),
                "case {case:?}: the refusal must state the whole set a key has to satisfy, got \
                 {message:?}"
            );
            assert!(
                message.starts_with("1 validation error detected: "),
                "case {case:?}: one fault is one counted finding, got {message:?}"
            );
            assert!(
                message.chars().count() <= super::super::MAX_MESSAGE_LENGTH,
                "case {case:?}: a refusal must fit the member it travels in, got {} characters",
                message.chars().count()
            );
        }
    }

    /// RULE: a request that breaks both halves at once earns ONE envelope counting one finding
    /// per offending SHAPE, and the map both clauses quote is quoted whole rather than elided.
    #[test]
    fn both_classes_are_counted_in_one_envelope() {
        let over_long_key = "k".repeat(usize::try_from(MAX_TAG_KEY_LENGTH).unwrap_or(128) + 1);
        let over_long_value = "v".repeat(usize::try_from(MAX_TAG_VALUE_LENGTH).unwrap_or(256) + 1);
        let entries = tags(&[(&over_long_key, "v"), ("env", &over_long_value)]);
        let message = tag_violation(TAG_MAP_MEMBER, &entries)
            .expect("a set breaking both halves is refused");
        assert!(
            message.starts_with("2 validation errors detected: "),
            "two faults are two counted findings, got {message:?}"
        );
        assert!(
            message.contains(&over_long_value),
            "the offending value is quoted whole, got {message:?}"
        );
        assert!(
            !message.contains("bytes]"),
            "the service states no byte-count elision, got {message:?}"
        );
    }
}
