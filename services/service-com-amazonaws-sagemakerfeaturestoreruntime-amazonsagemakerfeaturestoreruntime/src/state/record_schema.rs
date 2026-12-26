// SPDX-License-Identifier: CC0-1.0

//! A posted record against the SCHEMA of the feature group it is written to: which feature
//! names that group holds, which value member each feature's value belongs in, and which
//! values its declared type can hold.
//!
//! The runtime API carries none of that — a request names a feature group, names features
//! and states strings — so the schema is the one the control plane recorded with the
//! group's definition ([`::service_common::feature_store_groups::FeatureDefinitionRecord`],
//! the `FeatureDefinitions` the group was created with). Everything in this module reads
//! THAT, never the shape of one request: a record is held against the group it names, so
//! the same record is accepted by one group and refused by another.
//!
//! The three refusals a record's own shape earns are reported PER RECORD — the
//! single-record writer answers each as its modelled `ValidationError`, and a batch reports
//! it as that one entry's failure while the rest of the batch is written:
//!
//! * a record that states no value for a feature it MUST carry
//!   ([`required_feature_missing`]) — the group's record-identifier feature, whose value is
//!   the record's identity, and its event-time feature, which every read, expiry and
//!   ordering of the record is derived from;
//! * a record naming a feature the group does not declare ([`undefined_features`]), which
//!   belongs to no column of the group it is written to;
//! * a value stated anywhere but in the one of a `FeatureValue`'s two value members the
//!   feature it is stated for holds its value in ([`value_member_required`]):
//!   `ValueAsString` is "used when your CollectionType is None" and `ValueAsStringList`
//!   "when your CollectionType is a List, Set, or Vector", so EITHER member is the wrong
//!   one for a feature the group declares the other way — stated INSTEAD of the right one,
//!   BESIDE it, or neither stated at all.
//!
//! The fourth is NOT the record's own: a value no declared `FeatureType` can parse
//! ([`unparseable_value`]) is a malformed value in the REQUEST, which fails the whole call
//! before anything is written — so a batch carrying one stores none of its entries, not
//! even the entries whose values were sound.

/// The refusal a write answers for a record that states no value for a feature it must
/// carry.
///
/// One wording for every such feature, because it is one rule: the record the request
/// states is not a record of this feature group until it carries a value for it. The
/// VARIABLE part is the name of the feature the group's definition requires — its
/// `RecordIdentifierFeatureName` or its `EventTimeFeatureName` — never a name the request
/// chose.
pub fn required_feature_missing(feature_name: &str) -> String {
    format!(
        "Validation Error: Provided Record doesn't contain a required FeatureValue. \
         Provide a FeatureValue with the name [{feature_name}]."
    )
}

/// Which write of this data plane is refusing the record, because the two state the
/// undefined-feature refusal's one variable slot differently ([`undefined_features`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusingWrite {
    /// A write that states ONE record and answers the refusal as its own modelled
    /// `ValidationError`: the whole-record write and the partial update.
    OneRecord,
    /// One ENTRY of the batched write, whose refusal is reported in that call's `Errors`
    /// beside the entries that were written.
    BatchEntry,
}

/// What the batched write states where a single-record write names the undeclared features:
/// one phrase that names no feature at all.
const INVALID_ENTRIES: &str = "contain invalid entries";

/// The refusal a write answers for a record naming a feature the group's schema does not
/// declare: what the write states about the posted names, then the group they were written
/// to.
///
/// The FEATURE-NAME slot is the one part that follows the write: a write stating ONE record
/// names the undeclared names it posted, in the order the record posted them, while one
/// ENTRY of the batched write states the fixed phrase that names no feature
/// ([`INVALID_ENTRIES`]). The other variable part — the feature group the write was made to —
/// and all the fixed text are the same for both.
///
/// A name the record states more than once is named ONCE — a record holds one value per
/// feature name ([`crate::state::held_feature_values`]), so a repeated name is one name the
/// group does not declare — and the naming is the write-side counterpart of the read-side
/// wording ([`crate::state::undefined_feature_names`]), so a single-record write leaves no
/// caller guessing which of the names it stated the group has no column for.
pub fn undefined_features(group: &str, names: &[&str], by: RefusingWrite) -> String {
    let posted = match by {
        RefusingWrite::OneRecord => format!("[{}]", names.join(", ")),
        RefusingWrite::BatchEntry => INVALID_ENTRIES.to_owned(),
    };
    format!(
        "Validation Error: Provided values for Feature(s) {posted} which don't exist in \
         FeatureGroup [{group}]."
    )
}

/// The refusal a write answers for `record` naming a feature the group's recorded schema
/// does not declare ([`undefined_features`]), or `None` when every name it states is a
/// feature that group declares.
///
/// Read by EVERY write of this data plane, whole-record or partial: the features a feature
/// group has are the `FeatureDefinitions` the control plane recorded with it, so a posted
/// name outside them belongs to no column of the group the write targets and is refused the
/// same way whichever call states it — a partial update cannot merge a column into a record
/// that a whole-record write of the same name is refused for, and that every read of this
/// plane then insists does not exist ([`crate::state::projection_refusal`], the read-side
/// counterpart of this rule).
///
/// EVERY name the request states is read, not one per feature name: a request naming a stray
/// feature twice states it twice, and the refusal names it once.
pub fn undefined_feature_refusal(
    definition: &::service_common::feature_store_groups::FeatureGroupRecord,
    record: &[crate::ops::types::FeatureValue],
    by: RefusingWrite,
) -> Option<String> {
    undefined_feature_refusal_declared(definition, &definition.features_by_name(), record, by)
}

/// [`undefined_feature_refusal`] against a schema index already built, so a caller that
/// holds a record against several of these rules indexes the group's schema ONCE.
fn undefined_feature_refusal_declared(
    definition: &::service_common::feature_store_groups::FeatureGroupRecord,
    declared: &DeclaredFeatures<'_>,
    record: &[crate::ops::types::FeatureValue],
    by: RefusingWrite,
) -> Option<String> {
    // A group whose schema was recorded declares every feature a record of it may name: a
    // record naming any other belongs to no such group. Where NO schema was recorded there
    // is nothing to hold the names against, and the two features the definition fixes are
    // all that is known of the group.
    if declared.is_empty() {
        return None;
    }
    // The names the group declares no feature under, in the order the record posted them and
    // each named once. Held against a set rather than a scan of what is collected so far, so
    // a record of the modelled `Record`'s unbounded length costs one lookup per posted entry
    // rather than one per entry already collected.
    let mut named: ::std::collections::HashSet<&str> = ::std::collections::HashSet::new();
    let mut undefined: Vec<&str> = Vec::new();
    for posted in record {
        let name = posted.feature_name.as_str();
        if !declared.contains_key(name) && named.insert(name) {
            undefined.push(name);
        }
    }
    (!undefined.is_empty()).then(|| undefined_features(&definition.name, &undefined, by))
}

/// Which of a `FeatureValue`'s two value members a feature of a group holds its value in,
/// as the `CollectionType` the group declared that feature with states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueMember {
    /// `ValueAsString`: "The value in string format associated with a feature. Used when
    /// your CollectionType is None" (`FeatureValue$ValueAsString`) — a feature the group
    /// declares with no `CollectionType`, which holds ONE value.
    AsString,
    /// `ValueAsStringList`: "The list of values in string format associated with a feature.
    /// Used when your CollectionType is a List, Set, or Vector"
    /// (`FeatureValue$ValueAsStringList`) — a feature the group declares WITH a
    /// `CollectionType`, which holds a collection of values.
    AsStringList,
}

impl ValueMember {
    /// The member as the model spells it, which is how a refusal names it.
    #[must_use]
    pub const fn member_name(self) -> &'static str {
        match self {
            Self::AsString => "ValueAsString",
            Self::AsStringList => "ValueAsStringList",
        }
    }

    /// The OTHER of the two members — the one a feature holding its value in this member
    /// never holds a value in.
    const fn other(self) -> Self {
        match self {
            Self::AsString => Self::AsStringList,
            Self::AsStringList => Self::AsString,
        }
    }

    /// Whether `posted` carries THIS member at all.
    ///
    /// A member the request carries states the feature's value however much of it there is:
    /// a `ValueAsStringList` of no elements is a collection feature holding no value, which
    /// is not the same as a request stating neither member.
    fn stated_by(self, posted: &crate::ops::types::FeatureValue) -> bool {
        match self {
            Self::AsString => posted.value_as_string.is_some(),
            Self::AsStringList => posted.value_as_string_list.is_some(),
        }
    }

    /// Whether `posted` states its value in THIS member and in NOTHING else — the one way a
    /// feature holding its value in this member can be stated.
    ///
    /// The two members are read the same way, so the member the OTHER kind of feature holds
    /// its value in is a value stated outside this one whether the request states it instead
    /// of this member or beside it: a `FeatureValue` carrying both states one value for a
    /// feature that holds a collection, or a collection for a feature that holds one value,
    /// as much as a `FeatureValue` carrying only the other does.
    fn solely_stated_by(self, posted: &crate::ops::types::FeatureValue) -> bool {
        self.stated_by(posted) && !self.other().stated_by(posted)
    }
}

/// The refusal a write answers for a feature whose value is NOT in the value member the
/// group's declaration of that feature holds its value in.
///
/// "The value in string format associated with a feature. Used when your CollectionType is
/// None" (`FeatureValue$ValueAsString`), against "The list of values in string format
/// associated with a feature. Used when your CollectionType is a List, Set, or Vector"
/// (`FeatureValue$ValueAsStringList`): the two members are documented symmetrically, so the
/// group's declared `CollectionType` for a feature picks exactly ONE of them and a request
/// stating that feature's value anywhere else — in the other member, in that member BESIDE
/// the right one, or in neither — states no value this plane can hold for it. The wording
/// states the member the value has to be in, not the one a request happened to use.
pub fn value_member_required(member: ValueMember, feature_name: &str) -> String {
    format!(
        "Validation Error: {} required for feature [{feature_name}].",
        member.member_name()
    )
}

/// [`value_member_required`] for a feature the group declares with no `CollectionType`,
/// which holds its one value in `ValueAsString`.
pub fn value_as_string_required(feature_name: &str) -> String {
    value_member_required(ValueMember::AsString, feature_name)
}

/// The refusal the WHOLE request answers for a value the declared `FeatureType` of the
/// feature it is stated for cannot hold.
///
/// The type word and the range sentence are the type's own: an `Integral` is a 64-bit
/// signed integer and a `Fractional` is a 64-bit floating point number
/// ([`numeric_feature_type`]), which is what a value stated for such a feature is parsed
/// into. The VARIABLE part is the name of the feature the request stated the value for.
pub fn unparseable_value_refusal(feature_name: &str, feature_type: &NumericFeatureType) -> String {
    format!(
        "Validation Error: Attempted to parse the feature value for the feature named \
         [{feature_name}] into a FeatureValue of type {}. The provided value must be within \
         the range of a {}.",
        feature_type.declared,
        feature_type.range
    )
}

/// A `FeatureType` whose values are NUMBERS, so a value stated for it is parsed rather than
/// held as the string it arrived as: the type as the model's `FeatureType` enum spells it,
/// and the range of the number it is parsed into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumericFeatureType {
    /// The value of the model's `FeatureType` enum this is, as a refusal names it.
    pub declared: &'static str,
    /// The range of the number a value of this type is parsed into, as a refusal states it.
    pub range: &'static str,
}

/// The `Integral` feature type: "Integral: Integral features are whole numbers"
/// (`FeatureDefinition$FeatureType`), held as a 64-bit signed integer.
const INTEGRAL: NumericFeatureType = NumericFeatureType {
    declared: ::service_common::feature_store_groups::FEATURE_TYPE_INTEGRAL,
    range: "64 bit signed integer",
};

/// The `Fractional` feature type: a real number, held as a 64-bit floating point number.
const FRACTIONAL: NumericFeatureType = NumericFeatureType {
    declared: ::service_common::feature_store_groups::FEATURE_TYPE_FRACTIONAL,
    range: "64 bit floating point number",
};

/// The numeric feature type `feature_type` names, or `None` for `String` — the third value
/// of the `FeatureType` enum, whose values are held as the strings they arrive as and so
/// are parsed into nothing.
pub fn numeric_feature_type(feature_type: &str) -> Option<NumericFeatureType> {
    if feature_type == INTEGRAL.declared {
        Some(INTEGRAL)
    } else if feature_type == FRACTIONAL.declared {
        Some(FRACTIONAL)
    } else {
        None
    }
}

/// Which spelling the value of a feature group's EVENT-TIME feature may be written in, as
/// the `FeatureType` the group declared THAT feature with fixes it.
///
/// "An `EventTime` can be a `String` or `Fractional`. `Fractional`: `EventTime` feature
/// values must be a Unix timestamp in seconds. `String`: `EventTime` feature values must be
/// an ISO-8601 string in the format. The following formats are supported
/// `yyyy-MM-dd'T'HH:mm:ssZ` and `yyyy-MM-dd'T'HH:mm:ss.SSSZ`" (`EventTimeFeatureName`): the
/// declared type does not merely describe the value, it picks exactly ONE of the two
/// spellings an event time is written in — so the value stated for that feature is held
/// against its declared type like the value of every other feature of the group, not against
/// both spellings at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventTimeSpelling {
    /// The group declares its event-time feature `String`, whose event-time values are an
    /// ISO-8601 timestamp and nothing else.
    Iso8601,
    /// The group declares its event-time feature with a NUMERIC type, whose event-time
    /// values are a Unix timestamp in seconds — a value of that type
    /// ([`NumericFeatureType`]) and nothing else.
    EpochSeconds(NumericFeatureType),
    /// The group declares no feature under its own event-time feature name, which a group
    /// recorded with no schema at all never does: there is then no declared type to hold the
    /// value against, so either spelling of an event time is read.
    Either,
}

impl EventTimeSpelling {
    /// The spelling the event-time feature of `definition` states its value in.
    #[must_use]
    pub fn of(definition: &::service_common::feature_store_groups::FeatureGroupRecord) -> Self {
        let Some(declared) = definition
            .feature_definitions
            .iter()
            .find(|declared| declared.feature_name == definition.event_time_feature_name)
        else {
            return Self::Either;
        };
        match numeric_feature_type(&declared.feature_type) {
            Some(numeric) => Self::EpochSeconds(numeric),
            None => Self::Iso8601,
        }
    }

    /// The phrase a refusal names this spelling with — what the event-time feature of the
    /// group the write was made to must carry.
    #[must_use]
    pub const fn required(self) -> &'static str {
        match self {
            Self::Iso8601 => "an ISO-8601 timestamp",
            Self::EpochSeconds(_) => "a Unix timestamp in seconds",
            Self::Either => "an ISO-8601 timestamp or seconds since the epoch",
        }
    }
}

/// Whether `value` is a value of the numeric type `feature_type`.
///
/// An `Integral` holds a whole number a 64-bit signed integer can state, and a `Fractional`
/// a real number a 64-bit floating point number can state — so an infinity or a NaN is not
/// one either, there being no such feature value and no instant such a value could be an
/// event time at.
fn holds_value(feature_type: &NumericFeatureType, value: &str) -> bool {
    if feature_type == &INTEGRAL {
        value.parse::<i64>().is_ok()
    } else {
        value.parse::<f64>().is_ok_and(f64::is_finite)
    }
}

/// The REQUEST-level refusal for the first value `record` states that the declared
/// `FeatureType` of its feature cannot hold ([`unparseable_value_refusal`]), or `None` when
/// every value it states is one its feature's type holds.
///
/// Read against the group's recorded schema, so a feature the schema does not declare is
/// not parsed into anything — a record naming one is refused for that, per record
/// ([`undefined_features`]) — and neither is a `String` feature.
///
/// The group's EVENT-TIME feature is held against its declared type like every other
/// feature of the group: a group declaring it `Fractional` holds a Unix timestamp in
/// seconds there ("Fractional: EventTime feature values must be a Unix timestamp in
/// seconds", `EventTimeFeatureName`), which is a value of that type, so a value the type
/// cannot hold is refused here exactly as it is for any other feature declared that way.
/// Which of the two spellings an event time is written in the declared type ALSO fixes is
/// the event-time rule's ([`EventTimeSpelling`]), the one rule a `String`-declared
/// event-time feature is held by, there being no number to parse for it.
///
/// EVERY value the request states is read, not one value per feature name: a request that
/// names one feature twice states both values, and a value this service cannot parse is a
/// defect of the request whether or not another value would have replaced it.
pub fn unparseable_value(
    definition: &::service_common::feature_store_groups::FeatureGroupRecord,
    record: &[crate::ops::types::FeatureValue],
) -> Option<String> {
    let declared = definition.features_by_name();
    for posted in record {
        let Some(feature_type) = declared
            .get(posted.feature_name.as_str())
            .and_then(|declared| numeric_feature_type(&declared.feature_type))
        else {
            continue;
        };
        let unparseable = posted
            .value_as_string
            .iter()
            .chain(posted.value_as_string_list.iter().flatten())
            .any(|value| !holds_value(&feature_type, value));
        if unparseable {
            return Some(unparseable_value_refusal(&posted.feature_name, &feature_type));
        }
    }
    None
}

/// The refusal a WHOLE-RECORD write answers for `record` held against the schema of the
/// feature group it is written to, or `None` for a record that group can hold.
///
/// The three rules, in the order they are read: every feature the record names is one the
/// group declares, the two features the group's definition fixes are both stated, and each
/// value is in the member the feature it is stated for holds its value in.
///
/// `record` is the posted list; `held` is the one value per feature name the record HOLDS
/// out of it ([`crate::state::held_feature_values`]), which is what a repeated name settles
/// on and so what the member rule is read on.
pub fn whole_record_refusal(
    definition: &::service_common::feature_store_groups::FeatureGroupRecord,
    record: &[crate::ops::types::FeatureValue],
    held: &[&crate::ops::types::FeatureValue],
    by: RefusingWrite,
) -> Option<String> {
    // A group whose schema was recorded declares every feature a record of it may name: the
    // rule every write of this plane reads a posted record's names by
    // ([`undefined_feature_refusal`]), read here against the index this caller builds once.
    let declared = definition.features_by_name();
    if let Some(message) = undefined_feature_refusal_declared(definition, &declared, record, by) {
        return Some(message);
    }

    // The two features every record of the group carries a value for, read from the
    // group's definition: its identity and its event time.
    for required in [
        &definition.record_identifier_feature_name,
        &definition.event_time_feature_name,
    ] {
        if crate::state::held_scalar_feature(held, required) == crate::state::ScalarFeature::Absent
        {
            return Some(required_feature_missing(required));
        }
    }

    value_member_refusal_declared(definition, &declared, held)
}

/// The refusal a write answers for a feature whose value the request states anywhere but in
/// the value member the group declares that feature as holding its value in
/// ([`value_member_required`]), or `None` when every value is in the member its feature
/// holds its value in.
///
/// Read by every write of this data plane, whole-record or partial: the member a value
/// belongs in is a property of the FEATURE, so a value in the wrong one is refused the same
/// way whichever call states it — and it is refused in BOTH directions, a collection
/// feature's value stated as one string exactly as a one-value feature's value stated as a
/// list, whether the wrong member is stated INSTEAD of the right one or BESIDE it
/// ([`ValueMember::solely_stated_by`]). The two features the group's definition fixes hold
/// one value whatever the schema says — a record identifier is one value and an event time
/// one timestamp — so the rule holds for them even where no schema was recorded.
pub fn value_member_refusal(
    definition: &::service_common::feature_store_groups::FeatureGroupRecord,
    held: &[&crate::ops::types::FeatureValue],
) -> Option<String> {
    value_member_refusal_declared(definition, &definition.features_by_name(), held)
}

/// [`value_member_refusal`] against a schema index already built, so a caller that holds a
/// record against several of these rules indexes the group's schema ONCE.
fn value_member_refusal_declared(
    definition: &::service_common::feature_store_groups::FeatureGroupRecord,
    declared: &DeclaredFeatures<'_>,
    held: &[&crate::ops::types::FeatureValue],
) -> Option<String> {
    held.iter().find_map(|posted| {
        let member = declared_value_member(definition, declared, &posted.feature_name)?;
        (!member.solely_stated_by(posted))
            .then(|| value_member_required(member, &posted.feature_name))
    })
}

/// A feature group's recorded schema, indexed by feature name
/// ([`::service_common::feature_store_groups::FeatureGroupRecord::features_by_name`]).
type DeclaredFeatures<'a> = ::std::collections::HashMap<
    &'a str,
    &'a ::service_common::feature_store_groups::FeatureDefinitionRecord,
>;

/// The value member a feature of `definition` holds its value in, or `None` for a name that
/// group declares no feature under — a name there is no `CollectionType` for and so nothing
/// to hold the posted value's member against ([`undefined_feature_refusal`] is the rule such
/// a name is refused by, and a group whose schema was never recorded declares nothing at
/// all).
///
/// Either of the two features the definition fixes holds ONE value whatever the schema says:
/// a record identifier is one value and an event time one timestamp. Every other declared
/// feature takes its member from its `CollectionType` — `ValueAsStringList` for the `List`,
/// `Set` and `Vector` the model names, `ValueAsString` for a feature declared with none.
fn declared_value_member(
    definition: &::service_common::feature_store_groups::FeatureGroupRecord,
    declared: &DeclaredFeatures<'_>,
    feature_name: &str,
) -> Option<ValueMember> {
    if feature_name == definition.record_identifier_feature_name
        || feature_name == definition.event_time_feature_name
    {
        return Some(ValueMember::AsString);
    }
    declared.get(feature_name).map(|declared| {
        if declared.collection_type.is_none() {
            ValueMember::AsString
        } else {
            ValueMember::AsStringList
        }
    })
}
