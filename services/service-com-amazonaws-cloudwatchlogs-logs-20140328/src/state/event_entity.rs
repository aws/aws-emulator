// SPDX-License-Identifier: CC0-1.0

//! The ENTITY an accepted `PutLogEvents` attaches to the log events it stored, and the record
//! fields a read of such an event reports it under.
//!
//! `PutLogEvents$entity` is "the entity associated with the log events" of that call, and the
//! response reports `rejectedEntityInfo` "only [...] when the entity is rejected". So an entity
//! this service can READ ([`super::entity_rejection`]) is not merely accounted for and dropped:
//! it is the join between those events and the CloudWatch service or resource they came from, so
//! it is ATTACHED to each event the call stored, and every later read of one of those events
//! reports it. An entity that was rejected joins nothing — the call reported why it could not be
//! read — so the events it travelled with carry none.
//!
//! The attachment is PER EVENT, like every other property an ingestion decides
//! ([`super::StoredEvent`]): a later call carrying another entity, or none, changes what its own
//! events carry and rewrites nothing already stored.
//!
//! # The fields one attached entity surfaces as
//!
//! A read of a stored event reports it as a RECORD of field name/field value pairs
//! (`GetLogRecord`, `GetQueryResults`), so an attached entity is reported as one field per entry
//! of the two maps it carries, each named [`FIELD_PREFIX`], then the entity map the entry came
//! from — [`KEY_ATTRIBUTES_MEMBER`] for `Entity$keyAttributes` and [`ATTRIBUTES_MEMBER`] for
//! `Entity$attributes` — then the key the entry is stored under: `@entity.KeyAttributes.Type`
//! for the `Type` of an entity's identity (RECORDED), and `@entity.Attributes.<Name>` for an
//! additional attribute beside it. The value is the one the request submitted, byte for byte.
//!
//! Which fields those are is therefore decided by what the caller submitted and nothing else, so
//! an event whose entity named two key attributes reports two of them, and an event ingested
//! with no entity at all reports none.

use std::collections::BTreeMap;

use crate::ops::types::Entity;

/// The prefix every field an attached entity surfaces as carries: the fields CloudWatch Logs
/// generates for a stored event are the ones "that start with @"
/// (`super::insights::GENERATED_FIELDS`), and the entity's are generated from the ingestion
/// rather than named by the event's own message.
pub const FIELD_PREFIX: &str = "@entity.";

/// The field segment naming `Entity$keyAttributes`, "the attributes of the entity which identify
/// the specific entity", as the recorded field names spell that member.
pub const KEY_ATTRIBUTES_MEMBER: &str = "KeyAttributes";

/// The field segment naming `Entity$attributes`, "additional attributes of the entity that are
/// not used to specify the identity of the entity" — the same spelling rule as
/// [`KEY_ATTRIBUTES_MEMBER`], the member named in upper camel case.
pub const ATTRIBUTES_MEMBER: &str = "Attributes";

/// The entity ONE ingestion attached to the events it stored: the two maps the request carried,
/// exactly as it carried them.
///
/// Held as ordered maps so the fields an event reports are in one order however the request's own
/// JSON object was ordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachedEntity {
    /// `Entity$keyAttributes` as submitted.
    key_attributes: BTreeMap<String, String>,
    /// `Entity$attributes` as submitted.
    attributes: BTreeMap<String, String>,
}

impl AttachedEntity {
    /// The record fields this entity surfaces as, in field-name order: one per entry of either
    /// map, named as the module docs state.
    #[must_use]
    pub fn fields(&self) -> Vec<(String, String)> {
        let mut fields: Vec<(String, String)> = Vec::new();
        for (member, entries) in [
            (KEY_ATTRIBUTES_MEMBER, &self.key_attributes),
            (ATTRIBUTES_MEMBER, &self.attributes),
        ] {
            for (key, value) in entries {
                fields.push((format!("{FIELD_PREFIX}{member}.{key}"), value.clone()));
            }
        }
        fields
    }
}

/// The entity the events of this call are stored with: the one the request carried where this
/// service could READ it, and `None` for a request that carried none and for one whose entity was
/// rejected.
///
/// Whether it can be read is the SAME reading the response reports
/// ([`super::entity_rejection::rejection`]), so an entity reported as rejected is never attached
/// and one reported nowhere always is — a client cannot be told the entity was accepted and then
/// find the events unlinked from it.
#[must_use]
pub fn attached(entity: Option<&Entity>) -> Option<AttachedEntity> {
    let entity = entity?;
    if super::entity_rejection::rejection(Some(entity)).is_some() {
        return None;
    }
    Some(AttachedEntity {
        key_attributes: entries(entity.key_attributes.as_ref()),
        attributes: entries(entity.attributes.as_ref()),
    })
}

/// One map of an entity as the submitted entries it holds, and nothing for a map the request left
/// out.
fn entries(map: Option<&std::collections::HashMap<String, String>>) -> BTreeMap<String, String> {
    map.map(|map| {
        map.iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{attached, ATTRIBUTES_MEMBER, FIELD_PREFIX, KEY_ATTRIBUTES_MEMBER};
    use crate::ops::types::Entity;

    /// One entity from its two maps.
    fn entity(key_attributes: &[(&str, &str)], attributes: &[(&str, &str)]) -> Entity {
        let map = |entries: &[(&str, &str)]| {
            entries
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect::<std::collections::HashMap<String, String>>()
        };
        Entity {
            key_attributes: (!key_attributes.is_empty()).then(|| map(key_attributes)),
            attributes: (!attributes.is_empty()).then(|| map(attributes)),
        }
    }

    /// One row of the table below: the case, the entity, and the fields it surfaces as — `None`
    /// where nothing is attached at all.
    type Row = (&'static str, Option<Entity>, Option<Vec<(String, String)>>);

    /// RULE: an entity this service reads is attached and surfaces as one field per submitted
    /// entry, named by the map it came from and the key it is stored under; one it rejects, and a
    /// request that carried none, attach nothing.
    #[test]
    fn an_entity_surfaces_as_one_field_per_submitted_entry() {
        let rows: Vec<Row> = vec![
            (
                "a service entity naming its environment",
                Some(entity(
                    &[
                        ("Type", "Service"),
                        ("Name", "orders"),
                        ("Environment", "checkout"),
                    ],
                    &[],
                )),
                Some(vec![
                    (
                        format!("{FIELD_PREFIX}{KEY_ATTRIBUTES_MEMBER}.Environment"),
                        "checkout".to_string(),
                    ),
                    (
                        format!("{FIELD_PREFIX}{KEY_ATTRIBUTES_MEMBER}.Name"),
                        "orders".to_string(),
                    ),
                    (
                        format!("{FIELD_PREFIX}{KEY_ATTRIBUTES_MEMBER}.Type"),
                        "Service".to_string(),
                    ),
                ]),
            ),
            (
                "a resource entity, identified by its type and identifier",
                Some(entity(
                    &[
                        ("Type", "Resource"),
                        ("ResourceType", "AWS::EC2::Instance"),
                        ("Identifier", "i-0123456789abcdef0"),
                    ],
                    &[],
                )),
                Some(vec![
                    (
                        format!("{FIELD_PREFIX}{KEY_ATTRIBUTES_MEMBER}.Identifier"),
                        "i-0123456789abcdef0".to_string(),
                    ),
                    (
                        format!("{FIELD_PREFIX}{KEY_ATTRIBUTES_MEMBER}.ResourceType"),
                        "AWS::EC2::Instance".to_string(),
                    ),
                    (
                        format!("{FIELD_PREFIX}{KEY_ATTRIBUTES_MEMBER}.Type"),
                        "Resource".to_string(),
                    ),
                ]),
            ),
            (
                "a service entity carrying an additional attribute",
                Some(entity(
                    &[("Type", "Service"), ("Name", "orders")],
                    &[("AWS.ServiceNameSource", "UserConfiguration")],
                )),
                Some(vec![
                    (
                        format!("{FIELD_PREFIX}{KEY_ATTRIBUTES_MEMBER}.Name"),
                        "orders".to_string(),
                    ),
                    (
                        format!("{FIELD_PREFIX}{KEY_ATTRIBUTES_MEMBER}.Type"),
                        "Service".to_string(),
                    ),
                    (
                        format!("{FIELD_PREFIX}{ATTRIBUTES_MEMBER}.AWS.ServiceNameSource"),
                        "UserConfiguration".to_string(),
                    ),
                ]),
            ),
            (
                "an entity carrying a key name outside the five the member admits",
                Some(entity(
                    &[("Type", "Service"), ("Name", "orders"), ("Owner", "team-a")],
                    &[],
                )),
                None,
            ),
            (
                "an entity whose type is outside the catalogue",
                Some(entity(&[("Type", "NotAType"), ("Name", "orders")], &[])),
                None,
            ),
            ("no entity at all", None, None),
        ];

        for (case, entity, expected) in rows {
            let actual = attached(entity.as_ref()).map(|attached| attached.fields());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
