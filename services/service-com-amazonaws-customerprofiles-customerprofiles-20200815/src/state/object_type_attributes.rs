// SPDX-License-Identifier: CC0-1.0

//! The ATTRIBUTES of a profile object type: the fields its definition declares, and the
//! distinct values the objects ingested under it carry for one of them.
//!
//! An object type's attributes are the entries of its `Fields` map — "represents a field
//! in a ProfileObjectType" — so the attribute an operation addresses under
//! `/object-types/{ObjectTypeName}/attributes/{AttributeName}` is one of those entries,
//! and a name the type declares no field for names no attribute of it. Where the data of
//! an attribute sits inside an ingested object is the field's own `Source` ("a field of a
//! ProfileObject. For example: _source.FirstName"), read with the same path walk the
//! ingest reads a field with ([`super::source_value`]).
//!
//! Nothing here is stored a second time: an attribute's values are derived, on every read,
//! from the objects the domain already holds under that object type, so a value exists for
//! exactly as long as an object carrying it does.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::ListObjectTypeAttributeValuesItem;

use super::{
    field_source, source_value, to_date_time, Domain, StoredObjectType, StoredProfileObject,
};

/// How many digits a cursor's instant is padded to: enough for every second a `u64`
/// holds, so one cursor never sorts before another for being shorter.
const CURSOR_WIDTH: usize = 20;

/// What separates the two halves of a cursor: a character no modelled value of this
/// service carries, so it cannot appear inside the value half.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// One distinct value of one attribute of an object type: the value itself and the most
/// recent instant an object carrying it was ingested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributeValue {
    /// `ListObjectTypeAttributeValuesItem$Value` — "the actual value of the object type
    /// attribute", exactly as the ingested object carried it.
    pub value: String,
    /// `ListObjectTypeAttributeValuesItem$LastUpdatedAt` — "the timestamp of when the
    /// object type attribute value was most recently updated": the latest instant any
    /// object carrying this value was ingested, since one value may be carried by the
    /// objects of many profiles.
    pub last_updated_at: SystemTime,
}

impl AttributeValue {
    /// This value as one entry of a `ListObjectTypeAttributeValues` page.
    pub fn as_item(&self) -> ListObjectTypeAttributeValuesItem {
        ListObjectTypeAttributeValuesItem {
            value: self.value.clone(),
            last_updated_at: to_date_time(self.last_updated_at),
        }
    }

    /// The pagination cursor of this value: its instant counted DOWN from the largest one
    /// a cursor can hold and zero padded to a fixed width, then the value itself — so
    /// comparing two cursors as text puts the more recently updated value first, exactly
    /// the order [`attribute_values`] reports them in, and a value's cursor stays the same
    /// whatever else the domain ingests between two pages.
    pub fn cursor(&self) -> String {
        format!(
            "{:0width$}{CURSOR_SEPARATOR}{}",
            u64::MAX - self.reported_second(),
            self.value,
            width = CURSOR_WIDTH
        )
    }

    /// The whole second this value's instant is REPORTED as, which is the granularity every
    /// `timestamp` of this service travels at ([`to_date_time`]).
    ///
    /// It is the sort key as well as the cursor's first half, so the order a page is picked
    /// in cannot be finer than the order its cursors encode: a vec sorted on the full
    /// instant but paged on a second-granular cursor would resume at a position that is not
    /// where the previous page stopped.
    fn reported_second(&self) -> u64 {
        self.last_updated_at
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    }
}

/// The message the OBJECT-TYPE ATTRIBUTE surface words an attribute the object type
/// declares no field for with: the attribute kind and the name the request's
/// `{AttributeName}` label carried, then the object type it was looked for on and the
/// domain that object type was looked for in — the names its `{ObjectTypeName}` and
/// `{DomainName}` labels carried. Shared by the operations addressing one attribute of an
/// object type (`/domains/{DomainName}/object-types/{ObjectTypeName}/attributes/
/// {AttributeName}/...`), so the same undeclared name reads the same whichever of them was
/// called.
pub fn object_type_attribute_not_found(
    attribute_name: &str,
    object_type_name: &str,
    domain_name: &str,
) -> String {
    format!(
        "Attribute {attribute_name} not found for ObjectType {object_type_name} \
         and Domain {domain_name}"
    )
}

/// Where the data of the attribute `attribute_name` sits inside an object ingested under
/// `object_type`, or `None` when the type declares no field of that name — which is what
/// says the name is not an attribute of this object type at all.
///
/// The path is the field's own, resolved by the one definition the INGEST reads a field
/// with ([`super::field_source`]), so a read of an attribute's values and the write that
/// stored them cannot resolve a field differently.
pub fn attribute_source(object_type: &StoredObjectType, attribute_name: &str) -> Option<String> {
    let field = object_type.fields.as_ref()?.get(attribute_name)?;
    Some(field_source(attribute_name, Some(field)).to_string())
}

/// Every DISTINCT value the objects ingested under `object_type_name` carry at `source`,
/// most recently updated first.
///
/// One value is reported once however many objects carry it — "the most recent distinct
/// values for any specified attribute" — and the instant beside it is the latest at which
/// any of those objects was ingested, so a value two profiles share is one value as recent
/// as its most recent sighting. Ties are broken by the value itself, so a page's order is
/// stable across calls.
pub fn attribute_values(
    domain: &Domain,
    object_type_name: &str,
    source: &str,
) -> Vec<AttributeValue> {
    let mut latest: BTreeMap<String, SystemTime> = BTreeMap::new();
    for stored in domain.objects_of_type(object_type_name) {
        let Ok(object) = ::serde_json::from_str::<::serde_json::Value>(&stored.object) else {
            continue;
        };
        let Some(value) = source_value(&object, source) else {
            continue;
        };
        latest
            .entry(value)
            .and_modify(|at| *at = (*at).max(stored.last_updated_at))
            .or_insert(stored.last_updated_at);
    }

    let mut values: Vec<AttributeValue> = latest
        .into_iter()
        .map(|(value, last_updated_at)| AttributeValue {
            value,
            last_updated_at,
        })
        .collect();
    // The REPORTED second, not the stored instant: the cursor a page resumes at carries
    // that same second, so sorting on anything finer would order the vec differently from
    // the cursors paging walks it by.
    values.sort_by(|left, right| {
        right
            .reported_second()
            .cmp(&left.reported_second())
            .then_with(|| left.value.cmp(&right.value))
    });
    values
}

impl Domain {
    /// Every object this domain holds under one object type, across EVERY profile, in
    /// ascending (profile, unique key) order.
    ///
    /// The object type leads the store's key ([`super::ProfileObjectId`]), so these are a
    /// contiguous range of it. The per-profile walk is [`Domain::profile_objects_of`]; this
    /// is the whole type's, which is what an attribute of the type is read across.
    pub fn objects_of_type<'a>(
        &'a self,
        object_type_name: &'a str,
    ) -> impl Iterator<Item = &'a StoredProfileObject> + 'a {
        let from = (object_type_name.to_string(), String::new(), String::new());
        self.profile_objects
            .range(from..)
            .take_while(move |((object_type, _, _), _)| object_type == object_type_name)
            .map(|(_, stored)| stored)
    }
}
