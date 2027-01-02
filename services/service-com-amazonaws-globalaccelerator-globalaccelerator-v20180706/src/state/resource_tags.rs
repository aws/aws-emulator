// SPDX-License-Identifier: CC0-1.0

//! The TAGS this service holds on one resource, read and written by the ARN that names it.
//!
//! `ListTagsForResource` takes a `ResourceArn` and nothing else, and its modelled errors name
//! every resource kind of this service — an accelerator, a listener, an endpoint group and a
//! cross-account attachment — so one reading has to answer for all of them, and refuse an ARN
//! this store holds no resource for with the not-found error of the kind that ARN NAMES.
//!
//! `TagResource` addresses the same resources through the same ARN, so the tag set a read
//! answers is the one a tag write upserts into and a tag removal takes keys out of: every kind a
//! tag call can address carries a tag set on its own record, whether the create that made it
//! offered a `Tags` member (an accelerator of either kind, a cross-account attachment) or not (a
//! listener, an endpoint group), because a set that can be read has to be one that can be
//! written.
//!
//! One file of [`super`]'s, because the reading spans every map of this store rather than
//! belonging to any one of them.

use crate::ops::types::Tag;

use super::{GlobalAcceleratorState, ServiceArn, TaggedKind};

impl GlobalAcceleratorState {
    /// The tags this store holds on the resource `parsed` names, or `None` where it holds no
    /// resource under that ARN at all — which is what the caller answers the not-found error
    /// of `parsed.kind` for.
    pub fn tags_of_resource(&self, parsed: &ServiceArn<'_>) -> Option<Vec<(String, String)>> {
        let arn = parsed.resource_arn;
        match parsed.kind {
            TaggedKind::EndpointGroup => self
                .endpoint_groups
                .get(arn)
                .map(|record| record.tags.clone())
                .or_else(|| {
                    self.custom_routing_endpoint_groups
                        .get(arn)
                        .map(|record| record.tags.clone())
                }),
            TaggedKind::Listener => self
                .listeners
                .get(arn)
                .map(|record| record.tags.clone())
                .or_else(|| {
                    self.custom_routing_listeners
                        .get(arn)
                        .map(|record| record.tags.clone())
                }),
            TaggedKind::Attachment => self
                .cross_account_attachments
                .get(arn)
                .map(|record| record.tags.clone()),
            TaggedKind::Accelerator => self
                .accelerators
                .get(arn)
                .or_else(|| self.custom_routing_accelerators.get(arn))
                .map(|record| record.tags.clone()),
        }
    }

    /// The tag set of the resource `parsed` names, to WRITE: the same record
    /// [`Self::tags_of_resource`] reads, so a tag write and the tag read that follows it are
    /// about one stored set. `None` where this store holds no resource under that ARN.
    pub fn tags_of_resource_mut(
        &mut self,
        parsed: &ServiceArn<'_>,
    ) -> Option<&mut Vec<(String, String)>> {
        let arn = parsed.resource_arn;
        match parsed.kind {
            TaggedKind::EndpointGroup => match self.endpoint_groups.get_mut(arn) {
                Some(record) => Some(&mut record.tags),
                None => self
                    .custom_routing_endpoint_groups
                    .get_mut(arn)
                    .map(|record| &mut record.tags),
            },
            TaggedKind::Listener => match self.listeners.get_mut(arn) {
                Some(record) => Some(&mut record.tags),
                None => self
                    .custom_routing_listeners
                    .get_mut(arn)
                    .map(|record| &mut record.tags),
            },
            TaggedKind::Attachment => self
                .cross_account_attachments
                .get_mut(arn)
                .map(|record| &mut record.tags),
            TaggedKind::Accelerator => match self.accelerators.get_mut(arn) {
                Some(record) => Some(&mut record.tags),
                None => self
                    .custom_routing_accelerators
                    .get_mut(arn)
                    .map(|record| &mut record.tags),
            },
        }
    }
}

/// Tags ONE resource may hold at once: "Maximum number of tags per accelerator: 50" (Global
/// Accelerator quotas). It is also what bounds this store's resident size along the tag
/// dimension — a tag key and value are caller-supplied, so without a cap a caller could grow one
/// resource's record without limit.
pub const MAX_TAGS_PER_RESOURCE: usize = 50;

/// The sentence a tag write states when the set it would leave behind is past
/// [`MAX_TAGS_PER_RESOURCE`] — the same rule as [`super::accelerator_quota_exceeded_message`],
/// with the limit interpolated from the constant rather than written into the sentence.
pub fn tag_quota_exceeded_message() -> String {
    format!("a resource may hold at most {MAX_TAGS_PER_RESOURCE} tags")
}

/// Upsert `added` into the tag set `held`, BY KEY: a key the set already carries takes the new
/// value in the place it already occupies, and a key it does not carry joins the end of the set.
///
/// That is what makes a tag write additive — the set a later read answers is the union of what
/// the create was given and what every tag write since has added.
///
/// A write whose fresh keys would take the set past [`MAX_TAGS_PER_RESOURCE`] is refused and
/// writes NOTHING, so a refused call leaves the resource exactly as it was.
pub fn upsert_tags(
    held: &mut Vec<(String, String)>,
    added: Vec<(String, String)>,
) -> Result<(), String> {
    let fresh = added
        .iter()
        .filter(|(key, _)| !held.iter().any(|(existing, _)| existing == key))
        .count();
    if held.len().saturating_add(fresh) > MAX_TAGS_PER_RESOURCE {
        return Err(tag_quota_exceeded_message());
    }
    for (key, value) in added {
        match held.iter_mut().find(|(existing, _)| *existing == key) {
            Some(slot) => slot.1 = value,
            None => held.push((key, value)),
        }
    }
    Ok(())
}

/// The message a TAG WRITE states for a resource the store does not hold: the ARN the request
/// carried, ALONE.
///
/// Recorded wire behaviour on `TagResource`: this operation names the resource it could not find
/// by its ARN and states no sentence around it, unlike the reads and deletes of one resource
/// kind, which word the same error class as a sentence ([`super::accelerator_not_found_message`]).
/// The ARN is the request's, so a caller tagging many resources can attribute the refusal.
pub fn tagged_resource_not_found_message(resource_arn: &str) -> String {
    resource_arn.to_string()
}

/// Remove every key of `keys` from the tag set `held`: "When you specify a tag key, the action
/// removes both that key and its associated value" (`UntagResource`). A key the set does not
/// carry removes nothing, and the keys that stay keep the order they were added in.
pub fn remove_tags(held: &mut Vec<(String, String)>, keys: &[String]) {
    held.retain(|(key, _)| !keys.iter().any(|removed| removed == key));
}

/// The key/value pairs the store holds as the modelled `Tags` list, in the order they were
/// supplied — the reverse of [`super::tags_to_pairs`].
pub fn pairs_to_tags(pairs: &[(String, String)]) -> Vec<Tag> {
    pairs
        .iter()
        .map(|(key, value)| Tag {
            key: key.clone(),
            value: value.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a tag write upserts BY KEY — a repeated key takes the new value where it already
    /// sits, and a fresh key joins the end.
    #[test]
    fn a_tag_write_upserts_by_key() {
        let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
        /// One row: the case, the set held, the tags written, the set that results.
        type Row = (
            &'static str,
            Vec<(String, String)>,
            Vec<(String, String)>,
            Vec<(String, String)>,
        );
        let rows: [Row; 5] = [
            (
                "a write onto an empty set",
                vec![],
                vec![pair("owner", "probe")],
                vec![pair("owner", "probe")],
            ),
            (
                "a fresh key joins the end",
                vec![pair("suite", "tags")],
                vec![pair("owner", "probe")],
                vec![pair("suite", "tags"), pair("owner", "probe")],
            ),
            (
                "a held key takes the new value in place",
                vec![pair("suite", "tags"), pair("owner", "probe")],
                vec![pair("suite", "rewritten")],
                vec![pair("suite", "rewritten"), pair("owner", "probe")],
            ),
            (
                "several keys at once, held and fresh",
                vec![pair("suite", "tags")],
                vec![pair("owner", "probe"), pair("suite", "rewritten"), pair("phase", "task")],
                vec![pair("suite", "rewritten"), pair("owner", "probe"), pair("phase", "task")],
            ),
            (
                "an empty write leaves the set as it was",
                vec![pair("suite", "tags")],
                vec![],
                vec![pair("suite", "tags")],
            ),
        ];

        for (case, held, added, expected) in rows {
            let mut set = held;
            let written = upsert_tags(&mut set, added);
            assert!(
                written.is_ok(),
                "case {case:?}: expected the write to be taken, got {written:?}"
            );
            assert_eq!(
                set, expected,
                "case {case:?}: expected {expected:?}, got {set:?}"
            );
        }
    }

    /// RULE: a tag set is bounded — a write whose fresh keys would take it past the limit is
    /// refused and writes nothing, while a write that only rewrites keys the set already carries
    /// is taken even at the limit.
    #[test]
    fn a_tag_write_past_the_limit_is_refused_and_writes_nothing() {
        let filled = |count: usize| -> Vec<(String, String)> {
            (0..count)
                .map(|index| (format!("key-{index}"), index.to_string()))
                .collect()
        };
        let fresh = |count: usize| -> Vec<(String, String)> {
            (0..count)
                .map(|index| (format!("fresh-{index}"), index.to_string()))
                .collect()
        };
        // (case, the set held, the tags written, whether the write is taken)
        type LimitRow = (&'static str, usize, Vec<(String, String)>, bool);
        let rows: [LimitRow; 5] = [
            ("up to the limit in one write", 0, filled(MAX_TAGS_PER_RESOURCE), true),
            (
                "one key past the limit in one write",
                0,
                filled(MAX_TAGS_PER_RESOURCE + 1),
                false,
            ),
            ("the last key the limit admits", MAX_TAGS_PER_RESOURCE - 1, fresh(1), true),
            ("one key past a full set", MAX_TAGS_PER_RESOURCE, fresh(1), false),
            (
                // Rewriting a key the set already carries adds none, so a full set takes it.
                "a rewrite of a held key at the limit",
                MAX_TAGS_PER_RESOURCE,
                vec![("key-0".to_string(), "rewritten".to_string())],
                true,
            ),
        ];

        for (case, held, added, expected) in rows {
            let mut set = filled(held);
            let before = set.clone();
            let written = upsert_tags(&mut set, added);
            assert_eq!(
                written.is_ok(),
                expected,
                "case {case:?}: expected taken={expected}, got {written:?}"
            );
            if !expected {
                assert_eq!(
                    set, before,
                    "case {case:?}: expected a refused write to leave the set as it was"
                );
            }
            assert!(
                set.len() <= MAX_TAGS_PER_RESOURCE,
                "case {case:?}: expected at most {MAX_TAGS_PER_RESOURCE} tags, got {}",
                set.len()
            );
        }
    }

    /// RULE: a tag removal takes out the keys it names, leaves every other key in the order it
    /// was added, and removes nothing for a key the set does not carry.
    #[test]
    fn a_tag_removal_takes_out_the_keys_it_names() {
        let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
        let held = || {
            vec![
                pair("suite", "tags"),
                pair("owner", "probe"),
                pair("phase", "task"),
            ]
        };
        // (case, the keys removed, the set that is left)
        type RemovalRow = (&'static str, Vec<String>, Vec<(String, String)>);
        let rows: [RemovalRow; 5] = [
            ("no key at all", vec![], held()),
            (
                "one key in the middle",
                vec!["owner".to_string()],
                vec![pair("suite", "tags"), pair("phase", "task")],
            ),
            (
                "several keys at once",
                vec!["suite".to_string(), "phase".to_string()],
                vec![pair("owner", "probe")],
            ),
            (
                "a key the set does not carry",
                vec!["absent".to_string()],
                held(),
            ),
            (
                "every key the set carries",
                vec![
                    "suite".to_string(),
                    "owner".to_string(),
                    "phase".to_string(),
                ],
                vec![],
            ),
        ];

        for (case, keys, expected) in rows {
            let mut set = held();
            remove_tags(&mut set, &keys);
            assert_eq!(
                set, expected,
                "case {case:?}: expected {expected:?}, got {set:?}"
            );
        }
    }
}
