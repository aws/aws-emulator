// SPDX-License-Identifier: CC0-1.0

//! What a thing type's PROPERTIES may carry, and how a write of them changes a type the
//! registry already holds.
//!
//! `ThingTypeProperties` is the one shape BOTH writers of a thing type carry —
//! `CreateThingType` and `UpdateThingType` — so the ceiling on how many entries one of
//! its lists may hold ([`super::MAX_THING_TYPE_PROPERTY_ENTRIES`]) is stated once here and
//! read by both: a record keeps what the writer sent so a reader can hand it back, and
//! neither list has a modelled maximum, so without the ceiling one request would choose
//! how large a single record is.
//!
//! `UpdateThingType` "Updates a thing type". It addresses the type by the name it was
//! created under — the `@httpLabel` of `/thing-types/{thingTypeName}` — and is bound to
//! HTTP `PATCH` with `thingTypeProperties` and every member of it OPTIONAL
//! (`smithy_query(query="operation",operation="UpdateThingType")`,
//! `smithy_query(query="shape",shape="ThingTypeProperties")`).
//!
//! Only ONE of those members is updatable: a type's description and its searchable
//! attributes are settled when the type is created, and the MQTT 5 configuration is the
//! single part of a type's configuration a later write moves. A request whose
//! `thingTypeProperties` states any other member asks for a change this operation cannot
//! make, and is refused whole
//! ([`UNUPDATABLE_THING_TYPE_PROPERTIES_MESSAGE`]) with nothing written — so a caller never
//! finds a member it was refused on applied anyway. That is why the update is kept as
//! [`ThingTypeUpdate`] — a record of what was provided of the ONE updatable member —
//! rather than as the properties themselves: a whole-properties write could not tell "no
//! configuration given" from "no configuration wanted", and it could carry a member this
//! operation does not accept into the record.
//!
//! The write lives here rather than in the handler for the same reason
//! [`super::ComAmazonawsIotAwsiotserviceState::update_thing_group`]'s does: it is the
//! registry's own rule about which changes a type record takes, and a handler maps a
//! refusal onto the error ITS model declares.

use super::{
    not_found, ComAmazonawsIotAwsiotserviceState, PropagatingAttributeRecord,
    ThingTypeConfiguration, MAX_THING_TYPE_PROPERTY_ENTRIES,
};
use crate::ops::types::ThingTypeProperties;

/// The sentence a write of a thing type is refused with when one of the property lists it
/// carries holds more entries than [`MAX_THING_TYPE_PROPERTY_ENTRIES`], or `None` when
/// every list is within the ceiling.
///
/// Both writers of a thing type read it, so the two cannot disagree about which lists are
/// bounded or about how the refusal names them: the member whose list is over the ceiling
/// (in the modelled member path a client sent it under), the ceiling, and how many entries
/// the request actually carried. The lists are checked in the order the shape declares
/// them, so a request that is over on both is refused about the first.
pub fn over_long_thing_type_property_list(properties: &ThingTypeProperties) -> Option<String> {
    let entry_counts = [
        (
            "searchableAttributes",
            properties.searchable_attributes.as_ref().map_or(0, Vec::len),
        ),
        (
            "mqtt5Configuration.propagatingAttributes",
            properties
                .mqtt5_configuration
                .as_ref()
                .and_then(|configuration| configuration.propagating_attributes.as_ref())
                .map_or(0, Vec::len),
        ),
    ];
    entry_counts
        .into_iter()
        .find(|(_, count)| *count > MAX_THING_TYPE_PROPERTY_ENTRIES)
        .map(|(member, count)| {
            format!(
                "a thing type's {member} may carry at most {MAX_THING_TYPE_PROPERTY_ENTRIES} \
                 entries; this request carries {count}"
            )
        })
}

/// The sentence an update asking to change a member of `thingTypeProperties` other than
/// `mqtt5Configuration` is refused with: the modelled `InvalidRequestException` ("The
/// request is not valid", HTTP 400).
///
/// Fixed text in full — it names neither the type, nor the member at fault, nor any value
/// the request carried, so every such refusal states exactly this, and the one member an
/// update MAY change is what it names.
pub const UNUPDATABLE_THING_TYPE_PROPERTIES_MESSAGE: &str = "Can only update mqtt5Configuration.";

/// The sentence `properties` is refused with when it states a member this operation cannot
/// change, or `None` when the only member it states is the updatable one.
///
/// Every member of `ThingTypeProperties` other than `mqtt5Configuration` describes what the
/// type WAS created as, so STATING one — whatever value it carries, an empty list and an
/// empty description included — is what asks for the change that cannot be made; a request
/// that states none of them (including one carrying no properties at all) asks for nothing
/// that is refused here.
pub fn unupdatable_thing_type_properties(
    properties: &ThingTypeProperties,
) -> Option<&'static str> {
    let states_an_unupdatable_member = properties.thing_type_description.is_some()
        || properties.searchable_attributes.is_some();
    states_an_unupdatable_member.then_some(UNUPDATABLE_THING_TYPE_PROPERTIES_MESSAGE)
}

/// What an update asks the registry to change about one thing type: what the request
/// PROVIDED of the one updatable member, in the form the record keeps it.
///
/// `None` is "the request said nothing about this", which leaves the stored value alone;
/// `Some` is the value the type carries afterwards — including an empty list, which is a
/// request that states the type has no such entries any more.
#[derive(Debug, Clone, Default)]
pub struct ThingTypeUpdate {
    /// The `propagatingAttributes` of `ThingTypeProperties$mqtt5Configuration`, when the
    /// request carried that list. A request carrying an `mqtt5Configuration` that does not
    /// carry the list itself states nothing about the propagating attributes, the same way
    /// a request carrying no `mqtt5Configuration` at all does: the member is how the
    /// entries are carried.
    pub propagating_attributes: Option<Vec<PropagatingAttributeRecord>>,
}

impl From<ThingTypeProperties> for ThingTypeUpdate {
    /// The MQTT 5 configuration the request carried, and nothing else: the members an
    /// update cannot change are refused before the registry is reached
    /// ([`unupdatable_thing_type_properties`]), so none of them can travel into a record
    /// through here either.
    fn from(properties: ThingTypeProperties) -> Self {
        Self {
            propagating_attributes: properties
                .mqtt5_configuration
                .and_then(|configuration| configuration.propagating_attributes)
                .map(|attributes| {
                    attributes
                        .into_iter()
                        .map(PropagatingAttributeRecord::from)
                        .collect()
                }),
        }
    }
}

impl ThingTypeUpdate {
    /// Apply what was provided to `configuration`, leaving every member the request did
    /// not state as it stands.
    pub fn apply_to(self, configuration: &mut ThingTypeConfiguration) {
        if let Some(propagating_attributes) = self.propagating_attributes {
            configuration.propagating_attributes = propagating_attributes;
        }
    }
}

/// Why a thing type cannot take an update — what
/// [`ComAmazonawsIotAwsiotserviceState::update_thing_type`] answers instead of the updated
/// record.
///
/// It is the registry's reason, not a wire error: the handler maps it onto the error its
/// own model declares, and the wording lives here so one rule is stated once.
#[derive(Debug, Clone)]
pub enum ThingTypeUpdateRefusal {
    /// `thingTypeName` names no thing type this account holds.
    NotRegistered(String),
}

impl ThingTypeUpdateRefusal {
    /// What the refusal reports, in the wording this service states it in.
    pub fn message(&self) -> String {
        match self {
            Self::NotRegistered(thing_type_name) => {
                not_found::missing_thing_type_message(thing_type_name)
            }
        }
    }
}

impl ComAmazonawsIotAwsiotserviceState {
    /// Apply `update` to the thing type registered as `thing_type_name`: the ONE registry
    /// write that changes a type's configuration after it was created.
    ///
    /// A name the account holds no type under is refused and writes nothing, so the
    /// registry never grows a record an update addressed. The type's IDENTITY — its name,
    /// its id and its ARN — and its creation and deprecation instants are not part of an
    /// update: the model carries no member for any of them, so the record keeps what it
    /// was created (and deprecated) with, and only the MQTT 5 configuration a later
    /// `DescribeThingType` reports under `thingTypeProperties` moves.
    pub fn update_thing_type(
        &mut self,
        thing_type_name: &str,
        update: ThingTypeUpdate,
    ) -> Result<(), ThingTypeUpdateRefusal> {
        let thing_type = self.thing_types.get_mut(thing_type_name).ok_or_else(|| {
            ThingTypeUpdateRefusal::NotRegistered(thing_type_name.to_string())
        })?;
        update.apply_to(&mut thing_type.configuration);
        Ok(())
    }
}
