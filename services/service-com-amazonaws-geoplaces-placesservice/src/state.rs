// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-geoplaces-placesservice service.
//!
//! Amazon Location Service Places (`geo-places`) has no customer-created resources:
//! every operation it models is `@readonly` and reports over AWS's own place data.
//! That data therefore lives in this service's state, seeded once (the engine builds
//! the state through `Default` on first touch, atomically) with a deterministic
//! catalog of places across several countries and regions — see [`seed_catalog`] for
//! what that catalog has to cover and why.
//!
//! Every handler PROJECTS its response out of these records, so the results of
//! different operations agree: a `PlaceId` handed out by Autocomplete, Geocode,
//! SearchText, SearchNearby or ReverseGeocode resolves through GetPlace to the same
//! `Title` and `Address`, and a `Position` handed out by any of them
//! reverse-geocodes back to the place it came from.
//!
//! A record's `PlaceId` is part of that place data, carried on the record's own
//! row like its `Title`, its `Address` and its `Position` (see
//! [`PlaceRecord::with_place_id`]), so one place has one handle however it was
//! found and whatever the request asked for.
//!
//! Nothing here is mutated by a request. Every operation this crate implements is
//! `@readonly`, so even their pagination carries no server-side cursor: a `NextToken`
//! is a self-describing, opaque string (see [`encode_page_token`]) rather than an
//! entry written into state by a read, and so is the `QueryId` a Suggest query-term
//! suggestion hands out (see [`encode_query_id`]).

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::ops::types::{
    AccessPoint, Address, BusinessChain, Category, ContactDetails, Contacts, Country, CrossReference,
    FilterCircle, FoodType, Highlight, OpeningHours, PhonemeDetails, Region, StreetComponents,
    SubRegion, TimeZone, ValidationException, ValidationExceptionField,
};
mod business_chains;
pub use business_chains::*;
mod categories;
pub use categories::*;
mod cross_references;
pub use cross_references::*;
mod naming;
pub use naming::*;
mod page;
pub use page::*;
mod postal;
pub use postal::*;
/// Inherent methods only — what a position resolves to and what stands near it.
mod proximity;
/// How a name is PRONOUNCED: the module is public because it carries no name of
/// its own, only the projection it adds to [`PlaceRecord`].
pub mod pronunciation;
mod query_id;
pub use query_id::*;
mod seed;
use seed::seed_catalog;
mod intersections;
pub use intersections::*;
mod secondary;
pub use secondary::*;
mod translations;
pub use translations::*;

// ---------------------------------------------------------------------------
// Modeled vocabulary this module names
// ---------------------------------------------------------------------------

/// `PlaceType` values this catalog uses, from the model's `PlaceType` enum
/// (`PLACE_TYPE_VALUES` in `ops::types::shared_types`).
pub const PLACE_TYPE_POINT_OF_INTEREST: &str = "PointOfInterest";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`].
pub const PLACE_TYPE_POINT_ADDRESS: &str = "PointAddress";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`].
pub const PLACE_TYPE_SECONDARY_ADDRESS: &str = "SecondaryAddress";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`]. The type of a place that IS a street
/// crossing, whose address names the streets that cross there rather than a
/// street and a number ([`AddressRecord::intersection`]).
pub const PLACE_TYPE_INTERSECTION: &str = "Intersection";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`]. The type of a place that IS a street —
/// the run of it the place data holds, addressed by its name with no address
/// number of its own.
pub const PLACE_TYPE_STREET: &str = "Street";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`].
pub const PLACE_TYPE_LOCALITY: &str = "Locality";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`].
pub const PLACE_TYPE_DISTRICT: &str = "District";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`].
pub const PLACE_TYPE_SUB_REGION: &str = "SubRegion";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`].
pub const PLACE_TYPE_REGION: &str = "Region";
/// See [`PLACE_TYPE_POINT_OF_INTEREST`].
pub const PLACE_TYPE_COUNTRY: &str = "Country";

/// `TypePlacement` values, from the model's enum of the same name: where a street
/// type sits relative to the street's base name.
pub const TYPE_PLACEMENT_BEFORE: &str = "BeforeBaseName";
/// See [`TYPE_PLACEMENT_BEFORE`].
pub const TYPE_PLACEMENT_AFTER: &str = "AfterBaseName";

/// The `IntendedUse` value that says the caller will persist the results. The
/// per-operation docs state such requests "will be charged at a higher rate", i.e.
/// they fall in a different pricing bucket than the default `SingleUse`.
pub const INTENDED_USE_STORAGE: &str = "Storage";

/// The pricing TIER a catalog-search query is charged in, and the tier any query
/// that names the core-fields value of `AdditionalFeatures` falls in.
///
/// `PricingBucket` is "the pricing bucket for which the query is charged at"
/// (`GeocodeResponse$PricingBucket`), bound to `x-amz-geo-pricing-bucket` and
/// `@required` on every Places response. The model enumerates no values; recorded
/// behavior is that the tier names WHAT the request asked for before it names
/// which operation answered it, so a query that asks for the core fields by name
/// is charged in this one whichever operation served it, while a declared storage
/// use ([`PRICING_BUCKET_STORED`]) or a request for features beyond the core
/// result ([`PRICING_BUCKET_ADVANCED`]) moves it out of it and an operation asked
/// for nothing in particular is charged in its own tier
/// ([`PRICING_BUCKET_LABEL`]).
pub const PRICING_BUCKET_CORE: &str = "Core";

/// The tier a type-ahead query — one that completes what a user is typing rather
/// than searching the catalog — is charged in when it asks for nothing in
/// particular: recorded behavior is that those operations are priced together,
/// apart from the catalog searches' tier ([`PRICING_BUCKET_CORE`]).
pub const PRICING_BUCKET_LABEL: &str = "Label";

/// The tier a query that declares `IntendedUse: Storage` is charged in: the
/// per-operation docs say such requests "will be charged at a higher rate", so
/// they are a tier of their own rather than the operation's default tier.
///
/// The token is a value of the PRICING vocabulary, not of the request enum that
/// selects the tier: `IntendedUse` names what the caller will do with the results
/// ([`INTENDED_USE_STORAGE`]), while this names the rate the request is billed at,
/// so the two are spelled apart and the request value is never reported as a tier.
pub const PRICING_BUCKET_STORED: &str = "Stored";

/// The tier a query that asks for ADDITIONAL FEATURES is charged in.
///
/// `AdditionalFeatures` names "optional additional parameters such as time zone
/// that can be requested for each result" (`GetPlaceRequest$AdditionalFeatures`):
/// a request that asks for them is answered with data beyond the core fields, and
/// recorded behavior is that it is charged in this higher tier rather than in the
/// tier the same operation's core query falls in ([`PRICING_BUCKET_CORE`]).
pub const PRICING_BUCKET_ADVANCED: &str = "Advanced";

/// `ParsedQueryComponent$QueryComponent` for a span of a FREE-FORM query: the text
/// was recognized inside `QueryText` rather than supplied under a named
/// `QueryComponents` member.
pub const QUERY_COMPONENT_FREE_TEXT: &str = "Query";

/// The longest `ParsedQueryComponent$QueryComponent` the model can carry: that
/// member targets `SensitiveString` under `@length(min: 0, max: 11)`, so a longer
/// designation is not a value the member admits.
///
/// SOURCE: `com.amazonaws.geoplaces#ParsedQueryComponent`
/// (`smithy_query(query="shape",shape="ParsedQueryComponent")`).
pub const QUERY_COMPONENT_MAX_LENGTH: usize = 11;

/// `ParsedQueryComponent$QueryComponent` for a span that came from `source` — the
/// request member the text was read from — or `None` when that member's name is
/// longer than [`QUERY_COMPONENT_MAX_LENGTH`].
///
/// `QueryComponent` is an optional member, so a span whose source the modeled
/// length cannot spell is still reported in full — its indices, its value, and the
/// `ParsedQuery.Address` key it is filed under already name the component — just
/// without a designation the member cannot hold.
pub fn modeled_query_component(source: &str) -> Option<String> {
    (source.chars().count() <= QUERY_COMPONENT_MAX_LENGTH).then(|| source.to_string())
}

/// The address components a query is matched and parsed against, COARSEST FIRST:
/// the `GeocodeQueryComponents` members, which are also the members
/// `MatchScores.Components.Address` scores and `ParsedQuery.Address` keys.
pub const ADDRESS_COMPONENTS: [&str; 8] = [
    "Country",
    "Region",
    "SubRegion",
    "Locality",
    "District",
    "PostalCode",
    "Street",
    "AddressNumber",
];

/// `MatchScores.Components.Title` / `ParsedQuery.Title`, as
/// [`PlaceRecord::explain_match`] names the place's own name.
pub const TITLE_COMPONENT: &str = "Title";

/// Each [`ADDRESS_COMPONENTS`] entry with the `PlaceType`s a structured query
/// resolving at that level answers with.
///
/// A `GeocodeQueryComponents` member names an address LEVEL, so a structured query
/// resolves at the granularity of the finest member it supplies: the place that
/// satisfies "country X, region Y, locality Z" is the locality itself, not the
/// streets and businesses inside it.
pub const COMPONENT_GRANULARITY: [(&str, &[&str]); 8] = [
    ("Country", &[PLACE_TYPE_COUNTRY]),
    ("Region", &[PLACE_TYPE_REGION]),
    ("SubRegion", &[PLACE_TYPE_SUB_REGION]),
    ("Locality", &[PLACE_TYPE_LOCALITY]),
    ("District", &[PLACE_TYPE_DISTRICT]),
    ("PostalCode", &["PostalCode"]),
    ("Street", &[PLACE_TYPE_STREET, PLACE_TYPE_POINT_ADDRESS]),
    (
        "AddressNumber",
        &[
            PLACE_TYPE_POINT_ADDRESS,
            "InterpolatedAddress",
            "SecondaryAddress",
        ],
    ),
];

/// The `PlaceType`s a structured query answers with: those of the finest component
/// it supplied, or `None` when it supplied no component the model names.
pub fn granularity_place_types(
    components: &[(&'static str, String)],
) -> Option<&'static [&'static str]> {
    COMPONENT_GRANULARITY
        .iter()
        .rfind(|(component, _)| {
            components
                .iter()
                .any(|(supplied, _)| supplied == component)
        })
        .map(|(_, place_types)| *place_types)
}

/// Every `PlaceType` the model's enum declares, grouped into granularity LEVELS,
/// COARSEST LEVEL FIRST. The enum walks the place hierarchy down — a country
/// encloses a region, a region a sub-region, a sub-region a locality, and so on to
/// a single point inside a street — so the declaration order IS the granularity
/// order; the types grouped in one level name the same KIND of geometry (a line
/// for a street or an intersection, a single point for an address or the business
/// standing at it), so neither of them is finer than the other.
///
/// SOURCE: `com.amazonaws.geoplaces#PlaceType`
/// (`smithy_query(query="shape",shape="PlaceType")`).
pub const PLACE_TYPE_LEVELS: [&[&str]; 11] = [
    &[PLACE_TYPE_COUNTRY],
    &[PLACE_TYPE_REGION],
    &[PLACE_TYPE_SUB_REGION],
    &[PLACE_TYPE_LOCALITY],
    &[PLACE_TYPE_DISTRICT],
    &["SubDistrict"],
    &["PostalCode"],
    &["Block"],
    &["SubBlock"],
    &[PLACE_TYPE_INTERSECTION, PLACE_TYPE_STREET],
    &[
        PLACE_TYPE_POINT_OF_INTEREST,
        PLACE_TYPE_POINT_ADDRESS,
        "InterpolatedAddress",
        "SecondaryAddress",
        "InferredSecondaryAddress",
    ],
];

/// How FINE a `PlaceType` is: the higher the rank, the more specific the place.
///
/// A type [`PLACE_TYPE_LEVELS`] does not name ranks below every one it does, so an
/// unknown type never outranks a known one.
pub fn granularity_rank(place_type: &str) -> usize {
    PLACE_TYPE_LEVELS
        .iter()
        .position(|level| level.contains(&place_type))
        .map_or(0, |rank| rank + 1)
}

/// The `PlaceType`s of a NUMBERED STREET ADDRESS: the place one address number on
/// one street names — the address as the place data holds it, and the one
/// estimated along a street's range of numbers. They are the types that answer
/// "what is the address of this point", as distinct from the business standing at
/// it, the unit inside it, the crossing bounding its block, and the areas around
/// it; they are therefore also the types a MAIN address is held at, the ones a
/// secondary address adds its designators to
/// ([`main_address_of`](ComAmazonawsGeoplacesPlacesserviceState::main_address_of)).
///
/// SOURCE: `com.amazonaws.geoplaces#PlaceType`
/// (`smithy_query(query="shape",shape="PlaceType")`).
pub const NUMBERED_ADDRESS_PLACE_TYPES: [&str; 2] =
    [PLACE_TYPE_POINT_ADDRESS, "InterpolatedAddress"];

/// Is this `PlaceType` a numbered street address
/// ([`NUMBERED_ADDRESS_PLACE_TYPES`])?
pub fn is_numbered_address(place_type: &str) -> bool {
    NUMBERED_ADDRESS_PLACE_TYPES.contains(&place_type)
}

/// `AdditionalFeatures` values this emulator can answer, from the per-operation
/// `*AdditionalFeature` enums in the model.
pub const FEATURE_ACCESS: &str = "Access";
/// See [`FEATURE_ACCESS`].
pub const FEATURE_CONTACT: &str = "Contact";
/// See [`FEATURE_ACCESS`].
pub const FEATURE_TIME_ZONE: &str = "TimeZone";
/// See [`FEATURE_ACCESS`]. The feature that asks for how the result's own name and
/// the components of its address are PRONOUNCED ([`pronunciation`]).
pub const FEATURE_PHONEMES: &str = "Phonemes";
/// See [`FEATURE_ACCESS`]. The feature that asks for the third-party suppliers'
/// identifiers for the result ([`CrossReferenceRecord`]).
pub const FEATURE_CROSS_REFERENCES: &str = "CrossReferences";
/// See [`FEATURE_ACCESS`]. The feature that asks for the places RELATED to a
/// result by their secondary designators ([`RelatedPlaces`]).
pub const FEATURE_SECONDARY_ADDRESSES: &str = "SecondaryAddresses";
/// See [`FEATURE_ACCESS`]. The feature that asks for the street crossings near a
/// result ([`NearbyIntersections`]).
pub const FEATURE_INTERSECTIONS: &str = "Intersections";
/// See [`FEATURE_ACCESS`]. The value that names the CORE fields a response
/// carries anyway (`SuggestAdditionalFeature`, `AutocompleteAdditionalFeature`):
/// it gates no member of its own, so a request that asks for it alone asked for
/// nothing beyond the core result.
pub const FEATURE_CORE: &str = "Core";

/// The `AdditionalFeatures` ONE request asked for.
///
/// `AdditionalFeatures` is modeled the same way wherever it appears, so every
/// operation that declares it reports its gated members through here: which
/// feature gates which member, and the rule that a gated member is reported only
/// when the request asked for its feature, are decided once for the whole
/// service rather than per handler.
///
/// The per-operation `*AdditionalFeature` enums differ only in which values they
/// declare (`GetPlaceAdditionalFeature` carries `Contact`, say, while
/// `GeocodeAdditionalFeature` does not), and a value an operation's own enum
/// does not declare is already refused before a handler runs, so asking here
/// about a feature an operation cannot be sent simply answers `false`.
#[derive(Clone, Copy, Debug, Default)]
pub struct RequestedFeatures<'a> {
    asked: &'a [String],
}

impl<'a> RequestedFeatures<'a> {
    /// The features a request asked for; a request that named none asked for
    /// none, so every gated member is left unreported.
    pub fn new(asked: Option<&'a [String]>) -> Self {
        Self {
            asked: asked.unwrap_or_default(),
        }
    }

    /// Did the request ask for `feature`? Private: the gated projections below
    /// are the whole of this type's surface, so the gating decision cannot be
    /// taken anywhere but here.
    fn wants(&self, feature: &str) -> bool {
        self.asked.iter().any(|asked| asked == feature)
    }

    /// Did the request ask for anything BEYOND the core result — the question the
    /// pricing tier is resolved on ([`ComAmazonawsGeoplacesPlacesserviceState::pricing_bucket`])?
    ///
    /// Every value of these enums but [`FEATURE_CORE`] names data reported beside
    /// the core fields, so asking for any of them is asking for an additional
    /// feature; asking for the core fields alone, which an operation whose enum
    /// declares that value admits, asks for nothing extra.
    pub fn beyond_core(&self) -> bool {
        self.asked.iter().any(|asked| asked != FEATURE_CORE)
    }

    /// Did the request NAME the core fields and nothing else — the other question the
    /// pricing tier is resolved on
    /// ([`ComAmazonawsGeoplacesPlacesserviceState::pricing_bucket`])? A request that
    /// named no feature at all asked for nothing in particular, so it is not this case.
    ///
    /// [`FEATURE_CORE`] gates no member of its own, so naming it changes no
    /// reported member; what it does say is which fields the request is asking to
    /// be charged for, and recorded behavior is that such a query is charged in
    /// the core tier whichever operation served it.
    pub fn named_core_only(&self) -> bool {
        !self.asked.is_empty() && !self.beyond_core()
    }

    /// `Contacts` of `place`, reported only when the request asked for
    /// [`FEATURE_CONTACT`].
    pub fn contacts(&self, place: &PlaceRecord) -> Option<Contacts> {
        self.gate(FEATURE_CONTACT, || place.contacts_modeled())
    }

    /// `AccessPoints` of `place`, reported only when the request asked for
    /// [`FEATURE_ACCESS`].
    pub fn access_points(&self, place: &PlaceRecord) -> Option<Vec<AccessPoint>> {
        self.gate(FEATURE_ACCESS, || place.access_points_modeled())
    }

    /// `TimeZone` of `place`, reported only when the request asked for
    /// [`FEATURE_TIME_ZONE`].
    pub fn time_zone(&self, place: &PlaceRecord) -> Option<TimeZone> {
        self.gate(FEATURE_TIME_ZONE, || place.time_zone_modeled())
    }

    /// `Phonemes` of `place` AS THIS REQUEST RENDERS IT — the names the result
    /// itself reports, under its political view and language — reported only when
    /// the request asked for [`FEATURE_PHONEMES`].
    pub fn phonemes(
        &self,
        place: &PlaceRecord,
        political_view: Option<&str>,
        language: ResultLanguage<'_>,
    ) -> Option<PhonemeDetails> {
        self.gate(FEATURE_PHONEMES, || {
            place.phonemes_modeled_in(political_view, language)
        })
    }

    /// `CrossReferences` of `place`, reported only when the request asked for
    /// [`FEATURE_CROSS_REFERENCES`].
    pub fn cross_references(&self, place: &PlaceRecord) -> Option<Vec<CrossReference>> {
        self.gate(FEATURE_CROSS_REFERENCES, || place.cross_references_modeled())
    }

    /// The gating itself: a member the request did not ask the feature for is
    /// not reported, and one it did ask for is reported only where the place has
    /// it, since a place that records none of it reports none.
    ///
    /// Every gated projection of this service goes through here — the ones above
    /// and the related-place ones in [`RelatedPlaces`], which need the catalog as
    /// well as the record — so the rule itself is stated once.
    fn gate<T>(&self, feature: &str, project: impl FnOnce() -> Option<T>) -> Option<T> {
        self.wants(feature).then(project).flatten()
    }
}

/// `SuggestResultItemType` values, from the model's enum of the same name: what
/// one suggestion IS — a place the query names, or a query term to search with.
pub const SUGGEST_ITEM_PLACE: &str = "Place";
/// See [`SUGGEST_ITEM_PLACE`].
pub const SUGGEST_ITEM_QUERY: &str = "Query";

/// `QueryType` values, from the model's enum of the same name: the kinds of term
/// a `Query` suggestion can stand for. A food type is neither, so the catalog's
/// food-type vocabulary names no query suggestion of its own.
pub const QUERY_TYPE_CATEGORY: &str = "Category";
/// See [`QUERY_TYPE_CATEGORY`].
pub const QUERY_TYPE_BUSINESS_CHAIN: &str = "BusinessChain";

/// `ValidationExceptionReason` values, from the model's enum of the same name.
pub const REASON_MISSING: &str = "Missing";
/// See [`REASON_MISSING`].
pub const REASON_CANNOT_PARSE: &str = "CannotParse";
/// See [`REASON_MISSING`].
pub const REASON_FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";
/// See [`REASON_MISSING`].
pub const REASON_OTHER: &str = "Other";

/// The alternative ways a request says WHERE results should be: the group
/// Autocomplete, SearchText and Suggest each declare on their `BiasPosition`
/// member, in the order the request shape declares them. The names are the
/// MODEL's spellings of the members, which is how a message and a `FieldList`
/// entry name them.
pub const AREA_GROUP: [&str; 3] = ["BiasPosition", "Filter.BoundingBox", "Filter.Circle"];

/// The model's path to the filter member "a list of countries that all results
/// must be in" arrives on, spelled as the model spells it — which is how a refusal
/// names it. Every filter shape that declares the member nests it the same way, so
/// one path names it whichever operation was asked.
pub const INCLUDE_COUNTRIES_MEMBER: &str = "Filter.IncludeCountries";

/// The inclusive maximum of the modeled `DistanceMeters` range used by the result
/// items' `Distance` member (`range 0..4294967295`).
const DISTANCE_MAX: i64 = 4_294_967_295;

/// Default `MaxResults` for Geocode, SearchText and SearchNearby: "Default value:
/// 20" in each request shape's `MaxResults` documentation.
pub const DEFAULT_MAX_RESULTS: i32 = 20;

/// Default `MaxResults` for ReverseGeocode: "Default value: 1" in
/// `ReverseGeocodeRequest$MaxResults`.
pub const DEFAULT_REVERSE_MAX_RESULTS: i32 = 1;

/// The inclusive maximum of Geocode's, SearchText's, SearchNearby's and
/// ReverseGeocode's modeled `MaxResults` range (`range 1..100`), which is also the
/// maximum length of their `*ResultItemList` outputs (`len 0..100`).
pub const MAX_RESULTS_CEILING: i32 = 100;

/// Default `MaxResults` for Autocomplete: "Default value: 5" in
/// `AutocompleteRequest$MaxResults`.
pub const AUTOCOMPLETE_DEFAULT_MAX_RESULTS: i32 = 5;

/// The inclusive maximum of Autocomplete's modeled `MaxResults` range
/// (`range 1..20`), which is also the maximum length of its
/// `AutocompleteResultItemList` output (`len 0..20`).
pub const AUTOCOMPLETE_MAX_RESULTS_CEILING: i32 = 20;

/// One bounded numeric member's modeled `range`: the member a refusal names and
/// the inclusive floor and ceiling a value it carries has to lie between.
///
/// This is the service's ONE statement of how a bounded numeric request member is
/// refused — which bound is reported first, the wording of each, the member the
/// refusal names and the reason it carries — so every such member is refused the
/// same way and a change to that refusal is made once. The bounds are held as the
/// widest modeled integer width and compared as the `f64` a numeric leaf of any
/// width widens to, so a member modeled as an `integer` ([`LimitMemberRule`]), one
/// modeled as a `long` ([`QUERY_RADIUS`]) and one modeled as a `double`
/// ([`REVERSE_GEOCODE_HEADING`]) are all held to this one rule rather than each to
/// a copy of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeMemberRule {
    /// The input member the value is read from, which is also the field a refusal
    /// of an out-of-range value names.
    member: &'static str,
    /// The inclusive minimum of the member's modeled `range`.
    floor: i64,
    /// The inclusive maximum of the member's modeled `range`.
    ceiling: i64,
}

impl RangeMemberRule {
    /// The rule of a member named `member` modeling `floor..=ceiling`.
    pub const fn new(member: &'static str, floor: i64, ceiling: i64) -> Self {
        Self {
            member,
            floor,
            ceiling,
        }
    }

    /// Refuse a value outside `floor..=ceiling`, the modeled `range` of the member
    /// being read, naming that member and the bound it broke — whether or not the
    /// boundary validator caught it first, so an in-process caller gets the same
    /// answer as a client. A member the caller left unset breaks neither bound.
    pub fn check(self, requested: Option<i64>) -> Result<(), ValidationException> {
        match requested {
            Some(requested) => self.check_widened(requested as f64),
            None => Ok(()),
        }
    }

    /// As [`check`](RangeMemberRule::check) for a member modeled as a
    /// FLOATING-POINT number, whose value may be fractional (`Heading` is a
    /// `double`): the same bounds, named member and wording, because a declared
    /// `range` is one rule whatever numeric type carries the value. The member
    /// this covers carries a modeled `@default`, so there is always a value to
    /// check.
    pub fn check_decimal(self, requested: f64) -> Result<(), ValidationException> {
        self.check_widened(requested)
    }

    /// The bound check both entry points share, over the `f64` a numeric leaf of
    /// any modeled width is widened to — the same widening the boundary validator
    /// compares a `@range` in, so one value cannot be refused on the wire and
    /// served in process. A value that is not a number names no point of the
    /// range, so it breaks the floor.
    fn check_widened(self, requested: f64) -> Result<(), ValidationException> {
        let broken = if requested.is_nan() || requested < self.floor as f64 {
            Some(must_not_be_less_than(self.member, &self.floor.to_string()))
        } else if requested > self.ceiling as f64 {
            Some(must_not_be_greater_than(
                self.member,
                &self.ceiling.to_string(),
            ))
        } else {
            None
        };
        match broken {
            Some(message) => Err(validation_exception(
                REASON_FIELD_VALIDATION_FAILED,
                self.member,
                message,
            )),
            None => Ok(()),
        }
    }
}

/// The inclusive floor every limit member in this service models (`range 1..n`):
/// an answer cannot be sized smaller than one entry.
pub const LIMIT_MEMBER_FLOOR: i32 = 1;

/// One limit member's contract: the member a refusal names, the default its
/// request shape documents and the inclusive maximum its modeled `range`
/// declares.
///
/// Both halves of that contract are served from the same triple — [`check`]
/// refuses a value outside `1..=ceiling`, and [`page_size`] sizes the answer a
/// request is served — so a limit member states its name, its default and its
/// ceiling once and cannot validate against one bound while sizing by another.
///
/// [`check`]: LimitMemberRule::check
/// [`page_size`]: LimitMemberRule::page_size
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitMemberRule {
    /// The input member this limit is read from, which is also the field a
    /// refusal of an out-of-range value names.
    member: &'static str,
    /// What a request that names no limit is served, from the member's
    /// documented "Default value".
    default: i32,
    /// The inclusive maximum of the member's modeled `range`.
    ceiling: i32,
}

impl LimitMemberRule {
    /// The rule of a limit member named `member`, documenting `default` and
    /// modeling `1..=ceiling`.
    const fn new(member: &'static str, default: i32, ceiling: i32) -> Self {
        Self {
            member,
            default,
            ceiling,
        }
    }

    /// The rule of one operation's `MaxResults` member.
    const fn max_results(default: i32, ceiling: i32) -> Self {
        Self::new("MaxResults", default, ceiling)
    }

    /// This limit member as a bounded numeric member: its own name, floor and
    /// ceiling, held to the one [`RangeMemberRule`] every such member is refused
    /// by.
    pub const fn range(self) -> RangeMemberRule {
        RangeMemberRule::new(self.member, LIMIT_MEMBER_FLOOR as i64, self.ceiling as i64)
    }

    /// Refuse a limit outside `1..=ceiling`, the modeled `range` of the member
    /// being read: a member's own ceiling is part of its contract (Autocomplete's
    /// `MaxResults` is 20 where its siblings' is 100), so each one is held to the
    /// range its own model declares — by the one rule above, which every bounded
    /// numeric member of this service is refused by.
    pub fn check(self, requested: Option<i32>) -> Result<(), ValidationException> {
        self.range().check(requested.map(i64::from))
    }

    /// How many items one request is served: the limit the caller named, this
    /// member's documented default when the caller named none, held inside the
    /// modeled `1..=ceiling`. The clamp is what keeps an answer inside the bound
    /// [`check`](LimitMemberRule::check) refuses outside of, for a caller that
    /// reached a handler without passing it.
    pub fn page_size(self, requested: Option<i32>) -> usize {
        requested
            .unwrap_or(self.default)
            .clamp(LIMIT_MEMBER_FLOOR, self.ceiling) as usize
    }
}

/// Autocomplete's `MaxResults` rule ("Default value: 5", `range 1..20`).
pub const AUTOCOMPLETE_MAX_RESULTS: LimitMemberRule = LimitMemberRule::max_results(
    AUTOCOMPLETE_DEFAULT_MAX_RESULTS,
    AUTOCOMPLETE_MAX_RESULTS_CEILING,
);

/// Geocode's `MaxResults` rule ("Default value: 20", `range 1..100`).
pub const GEOCODE_MAX_RESULTS: LimitMemberRule =
    LimitMemberRule::max_results(DEFAULT_MAX_RESULTS, MAX_RESULTS_CEILING);

/// ReverseGeocode's `MaxResults` rule ("Default value: 1", `range 1..100`): the
/// one operation of the group whose default is not its siblings'.
pub const REVERSE_GEOCODE_MAX_RESULTS: LimitMemberRule =
    LimitMemberRule::max_results(DEFAULT_REVERSE_MAX_RESULTS, MAX_RESULTS_CEILING);

/// SearchNearby's `MaxResults` rule ("Default value: 20", `range 1..100`).
pub const SEARCH_NEARBY_MAX_RESULTS: LimitMemberRule =
    LimitMemberRule::max_results(DEFAULT_MAX_RESULTS, MAX_RESULTS_CEILING);

/// SearchText's `MaxResults` rule ("Default value: 20", `range 1..100`).
pub const SEARCH_TEXT_MAX_RESULTS: LimitMemberRule =
    LimitMemberRule::max_results(DEFAULT_MAX_RESULTS, MAX_RESULTS_CEILING);

/// Suggest's `MaxResults` rule ("Default value: 20", `range 1..100`).
pub const SUGGEST_MAX_RESULTS: LimitMemberRule =
    LimitMemberRule::max_results(DEFAULT_MAX_RESULTS, MAX_RESULTS_CEILING);

/// The inclusive bounds every radius member of this service declares on the
/// metres it names (`range 1..21000000` over `DistanceMeters`): `QueryRadius` on
/// ReverseGeocode and SearchNearby, and `FilterCircle$Radius` wherever a request
/// names a search circle. One radius rule, stated once, so a radius is held to
/// the same metres whichever member carries it.
pub const SEARCH_RADIUS_MIN: i64 = 1;
/// See [`SEARCH_RADIUS_MIN`].
pub const SEARCH_RADIUS_MAX: i64 = 21_000_000;

/// ReverseGeocode's and SearchNearby's `QueryRadius` rule (`DistanceMeters`,
/// `range 1..21000000`): a bounded numeric member like a limit member, refused by
/// the same [`RangeMemberRule`] over the `long` this one targets.
pub const QUERY_RADIUS: RangeMemberRule =
    RangeMemberRule::new("QueryRadius", SEARCH_RADIUS_MIN, SEARCH_RADIUS_MAX);

/// The inclusive bounds, in degrees, of the direction of travel a request names
/// (`ReverseGeocodeRequest$Heading` targets `Heading`, `range 0..360`): a whole
/// turn clockwise from true north, both ends of which name the North direction.
pub const HEADING_MIN: i64 = 0;
/// See [`HEADING_MIN`].
pub const HEADING_MAX: i64 = 360;

/// ReverseGeocode's `Heading` rule (`Heading`, a `double`, `range 0..360`): a
/// bounded numeric member like a limit member or a radius, refused by the same
/// [`RangeMemberRule`] over the fractional degrees this one admits.
pub const REVERSE_GEOCODE_HEADING: RangeMemberRule =
    RangeMemberRule::new("Heading", HEADING_MIN, HEADING_MAX);

/// The inclusive maximum of Suggest's modeled `MaxQueryRefinements` range
/// (`range 1..10`), which is also the maximum length of the `QueryRefinementList`
/// they are reported in (`len 0..10`).
///
/// The model documents no default for `MaxQueryRefinements`, so a request that
/// asks for no narrower bound is answered with as many refinements as the modeled
/// list carries.
pub const QUERY_REFINEMENTS_CEILING: i32 = 10;

/// Suggest's `MaxQueryRefinements` rule (no documented default, so the modeled
/// ceiling is also what an absent member is served, `range 1..10`): the same
/// limit-member contract as a `MaxResults`, named after the member it reads.
pub const SUGGEST_MAX_QUERY_REFINEMENTS: LimitMemberRule = LimitMemberRule::new(
    "MaxQueryRefinements",
    QUERY_REFINEMENTS_CEILING,
    QUERY_REFINEMENTS_CEILING,
);

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

/// Mean Earth radius in metres (IUGG mean radius), used for the great-circle
/// distances the service reports in `Distance`.
const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Metres in one degree of latitude on that sphere, used to size a `MapView` box
/// around a point.
const METRES_PER_DEGREE_LAT: f64 = EARTH_RADIUS_M * std::f64::consts::PI / 180.0;

/// Decimal places a reported WGS 84 coordinate carries.
///
/// Every coordinate this service reports — `Position`, `MapView`, `AccessPoints` —
/// is a `Double` the service rounds to this many fractional degrees (about a metre
/// of latitude), so a response carries a coordinate and not the full binary
/// expansion of whatever arithmetic produced it.
const COORDINATE_DECIMALS: u32 = 5;

/// `degrees` at the precision a reported coordinate carries
/// ([`COORDINATE_DECIMALS`]).
fn coordinate(degrees: f64) -> f64 {
    let scale = 10_f64.powi(COORDINATE_DECIMALS as i32);
    (degrees * scale).round() / scale
}

/// A `[longitude, latitude]` pair at reported coordinate precision.
fn coordinate_pair(position: [f64; 2]) -> [f64; 2] {
    [coordinate(position[0]), coordinate(position[1])]
}

/// A `[west, south, east, north]` box at reported coordinate precision.
fn coordinate_box(box_: [f64; 4]) -> [f64; 4] {
    [
        coordinate(box_[0]),
        coordinate(box_[1]),
        coordinate(box_[2]),
        coordinate(box_[3]),
    ]
}

/// A `[longitude, latitude]` pair taken from a modeled `Position` list, or `None`
/// when the list is not exactly two elements (the modeled `len 2..2` is refused at
/// the boundary, so that part only guards an in-process caller) or the pair is not
/// a position at all.
///
/// Every `Position` the model carries is documented as being "in World Geodetic
/// System (WGS 84) format", so a pair outside that range — or a non-finite one — is
/// no position, whichever member it arrived on: refusing it here is what holds a
/// `QueryPosition`, a `BiasPosition` and a filter circle's centre to one contract,
/// instead of ranking places by a distance computed from a meaningless coordinate.
pub fn position(values: &[f64]) -> Option<[f64; 2]> {
    match values {
        [longitude, latitude] if is_wgs84([*longitude, *latitude]) => {
            Some([*longitude, *latitude])
        }
        _ => None,
    }
}

/// A `[west, south, east, north]` box taken from a modeled `BoundingBox` list, or
/// `None` when the list is not exactly four elements (modeled `len 4..4`) or one
/// of the two corners it spells is no coordinate.
///
/// A box is two coordinates — `[west, south]` and `[east, north]`, each a
/// `[longitude, latitude]` pair, as `BoundingBox` documents ("a set 4
/// coordinates: `[{westward lng}, {southern lat}, {eastward lng}, {northern
/// lat}]`") — written as one list, so each corner is held to the same WGS 84
/// contract [`position`] holds a `Position` to: a corner outside that range, or a
/// non-finite one, is no coordinate and so names no area to search in.
///
/// A box whose west lies EAST of its east is an area all the same — one that
/// crosses the antimeridian (see [`box_contains`]) — so the corners bound each
/// other in nothing but the WGS 84 range.
pub fn bounding_box(values: &[f64]) -> Option<[f64; 4]> {
    match values {
        [west, south, east, north] if is_wgs84([*west, *south]) && is_wgs84([*east, *north]) => {
            Some([*west, *south, *east, *north])
        }
        _ => None,
    }
}

/// The great-circle distance between two WGS 84 positions, in whole metres,
/// clamped into the modeled `Distance` range.
pub fn distance_metres(from: [f64; 2], to: [f64; 2]) -> i64 {
    let (lon1, lat1) = (from[0].to_radians(), from[1].to_radians());
    let (lon2, lat2) = (to[0].to_radians(), to[1].to_radians());
    let half_delta_lat = ((lat2 - lat1) / 2.0).sin();
    let half_delta_lon = ((lon2 - lon1) / 2.0).sin();
    let chord = half_delta_lat.mul_add(
        half_delta_lat,
        lat1.cos() * lat2.cos() * half_delta_lon * half_delta_lon,
    );
    let metres = 2.0 * EARTH_RADIUS_M * chord.clamp(0.0, 1.0).sqrt().asin();
    metres.round().clamp(0.0, DISTANCE_MAX as f64) as i64
}

/// The `MapView` box of a place whose geometry is a POINT — an address, a point of
/// interest, an access point: "the bounding box enclosing the geometric shape (area
/// or line) that an individual result covers" degenerates to the point itself, so
/// the box the service reports is the small viewport it frames that point with,
/// [`POINT_EXTENT_M`] either side of it, rendered as `[west, south, east, north]`
/// the way the modeled `BoundingBox` documents.
///
/// A place with real AREA carries its own box instead
/// ([`PlaceRecord::with_map_view`]): nothing derives an area from a `PlaceType`.
fn point_view(position: [f64; 2]) -> [f64; 4] {
    let latitude_delta = POINT_EXTENT_M / METRES_PER_DEGREE_LAT;
    let cosine = position[1].to_radians().cos().abs().max(1e-6);
    let longitude_delta = POINT_EXTENT_M / (METRES_PER_DEGREE_LAT * cosine);
    [
        position[0] - longitude_delta,
        position[1] - latitude_delta,
        position[0] + longitude_delta,
        position[1] + latitude_delta,
    ]
}

/// Half the side of the viewport a point feature's [`point_view`] is framed with,
/// in metres.
const POINT_EXTENT_M: f64 = 150.0;

// ---------------------------------------------------------------------------
// Positions a caller supplies
// ---------------------------------------------------------------------------

/// The inclusive bounds, in degrees, of a World Geodetic System (WGS 84)
/// longitude: the meridians either side of the antimeridian.
pub const LONGITUDE_RANGE: std::ops::RangeInclusive<f64> = -180.0..=180.0;

/// The inclusive bounds, in degrees, of a WGS 84 latitude: the two poles.
pub const LATITUDE_RANGE: std::ops::RangeInclusive<f64> = -90.0..=90.0;

/// Is `[longitude, latitude]` a position in the World Geodetic System (WGS 84)
/// range the modeled `Position` documents?
pub fn is_wgs84(position: [f64; 2]) -> bool {
    let [longitude, latitude] = position;
    longitude.is_finite()
        && latitude.is_finite()
        && LONGITUDE_RANGE.contains(&longitude)
        && LATITUDE_RANGE.contains(&latitude)
}

/// The refusal a caller-supplied coordinate member earns: a list of the wrong
/// length broke the member's modeled `@length`, and a list of the right length
/// broke the range one of its coordinates had to be in, so the message states the
/// rule the value actually broke — and, for a coordinate out of range, the element
/// that broke it.
fn coordinate_exception(member: &str, values: &[f64], required: usize) -> ValidationException {
    let message = match coordinate_out_of_range(values).filter(|_| values.len() == required) {
        Some(index) => must_be_between(member, index, axis_range(index)),
        None => must_be_length(member, values.len(), required),
    };
    validation_exception(REASON_FIELD_VALIDATION_FAILED, member, message)
}

/// The `[longitude, latitude]` pair a caller supplied on a `Position` member, or
/// the `ValidationException` the request is refused with.
///
/// `member` is the MODEL's spelling of the member the pair arrived on, which is
/// how the message and the `FieldList` entry name it. Every caller-supplied
/// position goes through here, so one contract — [`position`]'s — answers a
/// `QueryPosition`, a `BiasPosition` and a filter circle's centre alike.
pub fn check_position(member: &str, values: &[f64]) -> Result<[f64; 2], ValidationException> {
    position(values).ok_or_else(|| coordinate_exception(member, values, 2))
}

/// As [`check_position`] for a `BoundingBox` member: the `[west, south, east,
/// north]` box a caller supplied, with each of its two corners held to the same
/// coordinate contract (see [`bounding_box`]), or the `ValidationException` the
/// request is refused with.
pub fn check_bounding_box(member: &str, values: &[f64]) -> Result<[f64; 4], ValidationException> {
    bounding_box(values).ok_or_else(|| coordinate_exception(member, values, 4))
}

// ---------------------------------------------------------------------------
// The area a request names
// ---------------------------------------------------------------------------

/// The MODEL's spelling of the member a bias position arrives on, which is how a
/// refusal about it names it.
const BIAS_POSITION_MEMBER: &str = "BiasPosition";

/// The model's path to the filter member a bounding box arrives on.
const BOUNDING_BOX_MEMBER: &str = "Filter.BoundingBox";

/// The model's path to the filter member a search circle's centre arrives on.
const CIRCLE_CENTER_MEMBER: &str = "Filter.Circle.Center";

/// The model's path to the filter member a search circle's radius arrives on.
const CIRCLE_RADIUS_MEMBER: &str = "Filter.Circle.Radius";

/// A search circle's `Radius` rule (`FilterCircle$Radius`, `DistanceMeters`,
/// `range 1..21000000`): the same bounded-numeric contract as the `QueryRadius`
/// carrying the same range ([`QUERY_RADIUS`]), so the two members of one circle
/// — its centre and its radius — are both re-checked where the circle is applied.
const CIRCLE_RADIUS: RangeMemberRule =
    RangeMemberRule::new(CIRCLE_RADIUS_MEMBER, SEARCH_RADIUS_MIN, SEARCH_RADIUS_MAX);

/// The `[longitude, latitude]` a request biased its results towards, `None` when
/// it named no bias, or the `ValidationException` the request is refused with when
/// what it named is no position.
///
/// A bias that is not a WGS 84 two-element position is refused, not ignored: see
/// [`check_position`], the one coordinate contract every caller-supplied
/// coordinate is held to. Shared by every operation that declares `BiasPosition`.
pub fn check_bias_position(
    values: Option<&[f64]>,
) -> Result<Option<[f64; 2]>, ValidationException> {
    match values {
        None => Ok(None),
        Some(values) => check_position(BIAS_POSITION_MEMBER, values).map(Some),
    }
}

/// The search AREA a request named: the three alternative ways a request says
/// WHERE — a `BiasPosition` to rank and measure from, a `Filter.BoundingBox` to
/// stay inside, a `Filter.Circle` to stay within and measure from — as
/// [`apply_search_area`](ComAmazonawsGeoplacesPlacesserviceState::apply_search_area)
/// takes them. An operation that declares only some of them leaves the rest
/// `None`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SearchArea<'a> {
    /// The validated `BiasPosition` ([`check_bias_position`]), which the operation
    /// resolves itself because the group's exclusivity is checked around it.
    pub bias_position: Option<[f64; 2]>,
    /// `Filter.BoundingBox` as the caller sent it, still to be validated.
    pub bounding_box: Option<&'a [f64]>,
    /// `Filter.Circle` as the caller sent it — the circle to stay within and the
    /// centre `Distance` is then measured from — its centre still to be validated.
    pub circle: Option<&'a FilterCircle>,
}

// ---------------------------------------------------------------------------
// Text normalization and matching
// ---------------------------------------------------------------------------

/// The tokens a piece of place text or a free-form query indexes as: lowercased,
/// with every non-alphanumeric character treated as a separator.
pub fn normalize_tokens(text: &str) -> Vec<String> {
    text.to_lowercase()
        .chars()
        .map(|character| if character.is_alphanumeric() { character } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// The `Id` this service reports for a food type whose localized name is `name`:
/// the name's [tokens](normalize_tokens) joined with `_`, so the id is one
/// punctuation-free, case-stable token however the catalog spells the name.
///
/// Minting an id and filtering on one go through this ONE function: a food-type
/// filter compares ids as strings, so the id a result hands out has to be the id
/// the filter derives for the same name — otherwise a client feeding back a
/// reported `Id` would filter on a token nothing ever compares against.
pub fn food_type_id(name: &str) -> String {
    normalize_tokens(name).join("_")
}

/// Where one word sits in the text it was read out of: the `[start, end)` span it
/// occupies as CHAR indices — the indices the modeled `StartIndex`/`EndIndex`
/// members report — and as BYTE offsets, so the word itself is sliced out in
/// constant time rather than rescanned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WordSpan {
    /// Char index of the word's first character in the whole text.
    pub start: usize,
    /// Char index one past the word's last character.
    pub end: usize,
    /// Byte offset of the word's first character in the whole text.
    pub byte_start: usize,
    /// Byte offset one past the word's last character.
    pub byte_end: usize,
}

impl WordSpan {
    /// The word AS THE TEXT SPELLS IT, sliced out of the text it was read from.
    pub fn of<'a>(&self, text: &'a str) -> &'a str {
        &text[self.byte_start..self.byte_end]
    }

    /// The word normalized the way an indexed term is ([`normalize_tokens`]), so a
    /// word of a query and a word of a result compare against each other through
    /// [`affinity`] under ONE normalization.
    pub fn normalized_in(&self, text: &str) -> String {
        self.of(text).to_lowercase()
    }
}

/// The words of a piece of text, in the order they occur in it, each with its
/// place: a word is a maximal run of alphanumeric characters, which is the same
/// rule [`normalize_tokens`] splits on.
///
/// This is the SINGLE segmentation in this service: a query text is segmented with
/// it so a `ParsedQueryComponent`/`QueryRefinement` span can point back into the
/// text the caller sent, and a result's own text is segmented with it so a
/// `Highlight` can mark the sections a query accounted for. Both therefore describe
/// the same words, with the same starts and ends, however the word rule changes.
pub fn word_spans(text: &str) -> Vec<WordSpan> {
    let mut spans: Vec<WordSpan> = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    for (char_index, (byte_index, character)) in text.char_indices().enumerate() {
        if character.is_alphanumeric() {
            if open.is_none() {
                open = Some((char_index, byte_index));
            }
        } else if let Some((start, byte_start)) = open.take() {
            spans.push(WordSpan {
                start,
                end: char_index,
                byte_start,
                byte_end: byte_index,
            });
        }
    }
    if let Some((start, byte_start)) = open {
        spans.push(WordSpan {
            start,
            end: text.chars().count(),
            byte_start,
            byte_end: text.len(),
        });
    }
    spans
}

/// The words of a piece of text AS IT SPELLS THEM: the same runs of alphanumeric
/// characters [`normalize_tokens`] splits on, each keeping its own casing, so a
/// word taken from the catalog is reported the way the catalog writes it.
pub fn display_words(text: &str) -> Vec<String> {
    word_spans(text)
        .into_iter()
        .map(|span| span.of(text).to_string())
        .collect()
}

/// Street-type words with their standard abbreviations: the pairs a query may use
/// interchangeably, so "Pennsylvania Avenue" and "Pennsylvania Ave" are one street,
/// and the words [`AddressRecord::street_components_modeled`] splits a street name
/// on. The English rows are USPS Publication 28 Appendix C1 standard suffix
/// abbreviations; the French rows are the equivalent La Poste abbreviations, for
/// this catalog's French addresses.
const STREET_TYPES: [(&str, &str); 25] = [
    ("aly", "alley"),
    ("av", "avenue"),
    ("ave", "avenue"),
    ("bd", "boulevard"),
    ("blvd", "boulevard"),
    ("brg", "bridge"),
    ("cir", "circle"),
    ("ct", "court"),
    ("cv", "cove"),
    ("dr", "drive"),
    ("expy", "expressway"),
    ("fwy", "freeway"),
    ("hwy", "highway"),
    ("imp", "impasse"),
    ("ln", "lane"),
    ("pkwy", "parkway"),
    ("pl", "place"),
    ("plz", "plaza"),
    ("r", "rue"),
    ("rd", "road"),
    ("sq", "square"),
    ("st", "street"),
    ("ter", "terrace"),
    ("trl", "trail"),
    ("wy", "way"),
];

/// Directional identifiers with their written-out forms (USPS Publication 28
/// Appendix B). A directional that leads or trails a street name locates the street
/// but is "not included in the base name" (`StreetComponents$Prefix`/`$Suffix`).
const DIRECTIONALS: [(&str, &str); 8] = [
    ("n", "north"),
    ("s", "south"),
    ("e", "east"),
    ("w", "west"),
    ("ne", "northeast"),
    ("nw", "northwest"),
    ("se", "southeast"),
    ("sw", "southwest"),
];

/// Is `short` the standard abbreviation of the whole word `long`?
fn abbreviates(short: &str, long: &str) -> bool {
    STREET_TYPES
        .iter()
        .chain(DIRECTIONALS.iter())
        .any(|(abbreviation, word)| *abbreviation == short && *word == long)
}

/// Is this normalized word a street type, written out or abbreviated?
fn is_street_type(word: &str) -> bool {
    STREET_TYPES
        .iter()
        .any(|(abbreviation, written)| *abbreviation == word || *written == word)
}

/// Is this normalized word a directional identifier, written out or abbreviated?
fn is_directional(word: &str) -> bool {
    DIRECTIONALS
        .iter()
        .any(|(abbreviation, written)| *abbreviation == word || *written == word)
}

/// How well an indexed term answers a piece of a query: 1 when they are the same
/// word or standard abbreviations of each other ([`STREET_TYPES`],
/// [`DIRECTIONALS`]), half when the query word is a leading part of the term (a
/// partially typed word, which is what a free-form query member documents), and
/// `None` when they are unrelated.
///
/// The half match is ONE-DIRECTIONAL on purpose. A shorter indexed term is not a
/// match for a longer query word unless the two are a known abbreviation pair, or
/// every street type in the catalog ("St") would half-match any query word that
/// happens to start with it ("Starbucks"), and a text search would answer with
/// places that have nothing to do with the query.
fn affinity(term: &str, wanted: &str) -> Option<f64> {
    if term.is_empty() || wanted.is_empty() {
        return None;
    }
    if term == wanted || abbreviates(term, wanted) || abbreviates(wanted, term) {
        return Some(1.0);
    }
    term.starts_with(wanted).then_some(0.5)
}

/// How well a multi-word value answers a multi-word piece of a place's text, or
/// `None` when any of its words answers none of the text's.
///
/// The score is the share of the LONGER of the two that was accounted for, word by
/// word, so "Broad Street" answers the street "Broad St" in full (the street type
/// is a standard abbreviation of the word) while "Broad" answers it by half: it
/// names part of it.
fn text_affinity(terms: &[String], wanted: &[String]) -> Option<f64> {
    if terms.is_empty() || wanted.is_empty() {
        return None;
    }
    let mut matched = 0.0;
    for word in wanted {
        matched += terms
            .iter()
            .filter_map(|term| affinity(term, word))
            .fold(f64::NAN, f64::max);
        if matched.is_nan() {
            return None;
        }
    }
    Some(matched / terms.len().max(wanted.len()) as f64)
}

/// One token of a query text: the word normalized the way an indexed term is, and
/// [where it sits](WordSpan) in the text the caller sent.
#[derive(Debug, Clone)]
struct QueryToken {
    /// The token as it indexes, from [`WordSpan::normalized_in`].
    text: String,
    /// The word's place in the query text.
    span: WordSpan,
}

/// A free-form query tokenized ONCE: the text and its tokens, so a request that
/// explains its match against many candidates does the tokenizing a single time.
///
/// The number of tokens is bounded by [`QUERY_TEXT_MAX`], which every operation
/// taking a free-form query enforces ([`check_query_text`]), so the matching work
/// one request can ask for has a fixed ceiling.
#[derive(Debug, Clone)]
pub struct QueryTokens<'a> {
    text: &'a str,
    tokens: Vec<QueryToken>,
}

impl<'a> QueryTokens<'a> {
    /// Tokenize a query text: the service's [word segmentation](word_spans) with
    /// each word normalized the way an indexed term is, so a parsed component can
    /// point back into the text the caller sent and its token compares against the
    /// words of a result through [`affinity`].
    ///
    /// `text` is the text AS THE REQUEST CARRIED IT: every index taken from these
    /// tokens is an offset into this string, so a caller slicing its own text with
    /// a reported span gets the reported value back. Normalizing the text first
    /// (trimming it, say) would shift every span off the value it points at.
    pub fn new(text: &'a str) -> Self {
        let tokens = word_spans(text)
            .into_iter()
            .map(|span| QueryToken {
                text: span.normalized_in(text),
                span,
            })
            .collect();
        Self { text, tokens }
    }

    /// Did the caller send any query text at all?
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// The normalized tokens alone, as [`normalize_tokens`] yields them: what a
    /// piece of a result's own text is matched against when the spans in the
    /// QUERY are not needed (highlighting a response, scoring a term).
    pub fn normalized(&self) -> Vec<String> {
        self.tokens.iter().map(|token| token.text.clone()).collect()
    }

    /// The span the text's words occupy as a whole: the `[start, end)` CHAR span
    /// from the first word through the last, with the text of that span, or `None`
    /// when the text spells no word at all.
    ///
    /// This is how a value that names ONE thing is parsed — a `QueryComponents`
    /// member names its address component with everything it spells — so the span
    /// reported for it locates its words inside the value the request carried,
    /// separators and all.
    pub fn whole_span(&self) -> Option<(i32, i32, &str)> {
        let first = self.tokens.first()?;
        let last = self.tokens.last()?;
        Some((
            first.span.start as i32,
            last.span.end as i32,
            &self.text[first.span.byte_start..last.span.byte_end],
        ))
    }

    /// Each token with the span it occupies in the query: the text AS THE CALLER
    /// TYPED IT, the normalized token it indexes as, and the `[start, end)` CHAR
    /// span — the indices a `QueryRefinement` reports.
    pub fn spans(&self) -> Vec<(&str, &str, i32, i32)> {
        self.tokens
            .iter()
            .map(|token| {
                (
                    token.span.of(self.text),
                    token.text.as_str(),
                    token.span.start as i32,
                    token.span.end as i32,
                )
            })
            .collect()
    }
}

/// Where a piece of a place's text was recognized inside a query, and how well.
#[derive(Debug, Clone)]
struct Located {
    score: f64,
    start_index: i32,
    end_index: i32,
    value: String,
}

/// Locate a place's own text (its name, or one of its address components) inside a
/// tokenized query: the best consecutive run of query tokens that answers it word
/// for word, scored as the mean [`affinity`] over those words, and reported with
/// the span and the text AS THE CALLER TYPED IT.
///
/// The span's text is built ONCE, for the run that is kept, and sliced by the byte
/// offsets the tokens carry: scanning the query again per candidate run would make
/// the work grow with the SQUARE of the query's length.
fn locate(query: &QueryTokens<'_>, text: &str) -> Option<Located> {
    let wanted = normalize_tokens(text);
    let tokens = query.tokens.as_slice();
    if wanted.is_empty() || wanted.len() > tokens.len() {
        return None;
    }
    let mut best: Option<(f64, usize)> = None;
    for (offset, window) in tokens.windows(wanted.len()).enumerate() {
        let mut total = 0.0;
        for (token, word) in window.iter().zip(&wanted) {
            match affinity(word, &token.text) {
                Some(score) => total += score,
                None => {
                    total = f64::NAN;
                    break;
                }
            }
        }
        if total.is_nan() {
            continue;
        }
        let score = total / wanted.len() as f64;
        if best.is_none_or(|(kept, _)| score > kept) {
            best = Some((score, offset));
        }
    }
    let (score, offset) = best?;
    let first = &tokens[offset];
    let last = &tokens[offset + wanted.len() - 1];
    Some(Located {
        score,
        start_index: first.span.start as i32,
        end_index: last.span.end as i32,
        value: query.text[first.span.byte_start..last.span.byte_end].to_string(),
    })
}

// ---------------------------------------------------------------------------
// Highlighting a RESULT's own text
// ---------------------------------------------------------------------------

/// The inclusive maximum number of entries a `HighlightList` carries
/// (`HighlightList`, `len 0..200`).
pub const HIGHLIGHT_LIST_MAX: usize = 200;

/// One section of a piece of a RESULT's text that a query's terms accounted for:
/// the span it occupies in that text, as the CHAR indices a `Highlight` reports,
/// and the text of the span as the response carries it.
///
/// `AutocompleteHighlights` is documented as "how the parts of the response element
/// matched the input query by returning the sections OF THE RESPONSE which matched
/// to input query terms", so a highlight points into the text the response reports —
/// a result's `Title` or one of its address components — and not into the query.
/// It is the complement of [`ComponentMatch`], which points into the query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextHighlight {
    /// `Highlight$StartIndex`: the first char of the section.
    pub start_index: i32,
    /// `Highlight$EndIndex`: one past its last char.
    pub end_index: i32,
    /// `Highlight$Value`: the section as the response spells it.
    pub value: String,
}

/// One word of a piece of a result's own text, with where it sits in that text.
struct TextWord<'a> {
    /// The word as the text spells it.
    text: &'a str,
    /// The word's place in the whole text.
    span: WordSpan,
    /// The word normalized the way an indexed term is ([`normalize_tokens`]), so
    /// it compares against a query token through [`affinity`].
    normalized: String,
}

/// The words of a piece of text: the runs of alphanumeric characters
/// [`normalize_tokens`] splits on ([`word_spans`]), each one keeping its place in
/// the text and the normalization a query token is compared against.
fn words_of(text: &str) -> Vec<TextWord<'_>> {
    word_spans(text)
        .into_iter()
        .map(|span| TextWord {
            text: span.of(text),
            span,
            normalized: span.normalized_in(text),
        })
        .collect()
}

/// The sections of one piece of a result's text that a query's terms accounted
/// for, in the order they occur in that text.
///
/// A word of the text is a section when a query term [matches] it: the WHOLE word
/// where the term named it in full (or by a standard abbreviation of it), and the
/// leading characters a partially typed term covers otherwise — which is what a
/// client asked to complete a query highlights as the user types. Two sections with
/// no word of their own between them are reported as ONE section, because the
/// characters separating them (a space, a comma) are not text the query left
/// unmatched.
///
/// [matches]: affinity
pub fn highlight_matches(text: &str, query_tokens: &[String]) -> Vec<TextHighlight> {
    // `[char start, char end, byte start, byte end]` of each section, so a section
    // that grows by joining the next one is sliced out of the text once, at the end.
    let mut spans: Vec<[usize; 4]> = Vec::new();
    for word in words_of(text) {
        let matched = query_tokens
            .iter()
            .filter_map(|token| match affinity(&word.normalized, token)? {
                score if score >= 1.0 => Some(word.normalized.chars().count()),
                _ => Some(token.chars().count()),
            })
            .max();
        let Some(matched) = matched else {
            continue;
        };
        // Taken off the word AS THE TEXT SPELLS IT: a highlight's value is a
        // section of the response, so it keeps the response's own casing. Counting
        // the characters taken rather than assuming `matched` of them is what keeps
        // the span right for a word whose lowercase form is longer than itself.
        let taken: String = word.text.chars().take(matched).collect();
        if taken.is_empty() {
            continue;
        }
        let char_end = word.span.start + taken.chars().count();
        let byte_end = word.span.byte_start + taken.len();
        let joins_previous = spans.last().is_some_and(|last| {
            !text[last[3]..word.span.byte_start]
                .chars()
                .any(char::is_alphanumeric)
        });
        match spans.last_mut().filter(|_| joins_previous) {
            Some(last) => {
                last[1] = char_end;
                last[3] = byte_end;
            }
            None => spans.push([word.span.start, char_end, word.span.byte_start, byte_end]),
        }
    }
    spans
        .into_iter()
        .take(HIGHLIGHT_LIST_MAX)
        .map(|[start, end, byte_start, byte_end]| TextHighlight {
            start_index: start as i32,
            end_index: end as i32,
            value: text[byte_start..byte_end].to_string(),
        })
        .collect()
}

/// The modeled `Highlight` list for one piece of a result's text, or `None` when
/// the query named none of it: every `HighlightList` member is optional on every
/// shape that carries one, so "the query matched nothing here" is an ABSENT member
/// rather than an empty list.
pub fn modeled_highlights(text: &str, query_tokens: &[String]) -> Option<Vec<Highlight>> {
    let found = highlight_matches(text, query_tokens);
    (!found.is_empty()).then(|| {
        found
            .into_iter()
            .map(|section| Highlight {
                start_index: Some(section.start_index),
                end_index: Some(section.end_index),
                value: Some(section.value),
            })
            .collect()
    })
}

/// One component of a place that a query matched: how well, and the span of the
/// query it was recognized in.
#[derive(Debug, Clone)]
pub struct ComponentMatch {
    /// The component matched: a [`ADDRESS_COMPONENTS`] entry, or
    /// [`TITLE_COMPONENT`].
    pub component: &'static str,
    /// `MatchScore`: 1 when every word was recognized in full (modeled `range
    /// 0..1`).
    pub score: f64,
    /// `ParsedQueryComponent$StartIndex`.
    pub start_index: i32,
    /// `ParsedQueryComponent$EndIndex`.
    pub end_index: i32,
    /// `ParsedQueryComponent$Value`: the text as the caller sent it.
    pub value: String,
    /// `ParsedQueryComponent$QueryComponent`: the request member the text came
    /// from — a `QueryComponents` member's name, or
    /// [`QUERY_COMPONENT_FREE_TEXT`] — as far as the member's modeled length can
    /// spell it, which is what [`modeled_query_component`] decides.
    pub query_component: Option<String>,
}

/// How a query matched one place, component by component: the data behind a
/// geocode result's `MatchScores` and `ParsedQuery`.
#[derive(Debug, Clone, Default)]
pub struct MatchExplanation {
    /// `MatchScoreDetails$Overall`.
    pub overall: f64,
    /// The place's own name, where the query named it.
    pub title: Option<ComponentMatch>,
    /// The address components the query named, coarsest first.
    pub components: Vec<ComponentMatch>,
}

impl MatchExplanation {
    /// The best score recorded for one component, or 0 when the query never named
    /// it: `MatchScore` carries a modeled `@default` of 0, which is "no tokens were
    /// matched" (`ComponentMatchScores`).
    pub fn score_of(&self, component: &str) -> f64 {
        self.components
            .iter()
            .filter(|matched| matched.component == component)
            .map(|matched| matched.score)
            .fold(0.0, f64::max)
    }

    /// The parsed spans recorded for one component, in the order they were parsed,
    /// or `None` when the query never named it.
    pub fn spans_of(&self, component: &str) -> Option<Vec<&ComponentMatch>> {
        let spans: Vec<&ComponentMatch> = self
            .components
            .iter()
            .filter(|matched| matched.component == component)
            .collect();
        (!spans.is_empty()).then_some(spans)
    }

    /// Did the query name anything at all about this place?
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.components.is_empty()
    }
}

/// A candidate place and why it is one: its position in [`places`], the relevance
/// of the match, and its distance in metres from the request's reference position
/// — the `QueryPosition`, the `BiasPosition`, or the centre of the circle the
/// filter named — or 0 when the request named none of them.
///
/// [`places`]: ComAmazonawsGeoplacesPlacesserviceState::places
#[derive(Debug, Clone, Copy)]
pub struct Scored {
    pub index: usize,
    pub score: f64,
    /// How much of the query named the place's OWN name (its title or one of its
    /// alternate names), as [`PlaceRecord::name_score`] measures it. It is NOT
    /// the reported `MatchScore` — it only ranks two places the query matched
    /// equally well (see [`order_by_relevance`]).
    ///
    /// [`order_by_relevance`]: ComAmazonawsGeoplacesPlacesserviceState::order_by_relevance
    pub name_score: f64,
    /// How much of the place's OWN NAME the query named, as
    /// [`PlaceRecord::names_named_share`] measures it: the share of the NAME,
    /// where [`Self::name_score`] is the share of the QUERY. It is NOT a reported
    /// `MatchScore` — it ranks the place the query NAMED ahead of the place that
    /// merely sits in an area the query named (see [`order_by_relevance`]).
    ///
    /// [`order_by_relevance`]: ComAmazonawsGeoplacesPlacesserviceState::order_by_relevance
    pub named_share: f64,
    pub distance: i64,
}

impl Scored {
    /// Did the query name one of this place's names IN FULL — every word of it,
    /// each word whole ([`Scored::named_share`])? That is what tells the place a
    /// query NAMES from a place whose name it names a fragment of, and it is the
    /// line [`order_by_relevance`] ranks above proximity.
    ///
    /// [`order_by_relevance`]: ComAmazonawsGeoplacesPlacesserviceState::order_by_relevance
    #[must_use]
    pub fn names_the_whole_name(&self) -> bool {
        self.named_share >= 1.0
    }
}

/// One query TERM a free-form query names: a category or a business chain the
/// catalog holds, as [`QueryVocabulary::terms`] finds it. It is what a `Query`
/// suggestion stands for — the follow-on query a caller can run instead of one
/// place.
#[derive(Debug, Clone)]
pub struct QueryTerm {
    /// The term as the catalog spells it, which is the suggestion's `Title`.
    pub term: String,
    /// `SuggestQueryResult$QueryType`: [`QUERY_TYPE_CATEGORY`] or
    /// [`QUERY_TYPE_BUSINESS_CHAIN`].
    pub query_type: &'static str,
    /// How much of the query the term's own words accounted for, scored the way
    /// [`PlaceRecord::text_score`] scores a record. Never reported — it only
    /// ranks two terms the query named.
    pub score: f64,
    /// How much of the TERM's own name the query named, as [`named_share`]
    /// measures it — the same measure [`Scored::name_score`] carries for a place.
    /// Never reported: it ranks a term the caller typed most of ahead of a longer
    /// one that merely contains the word, and ranks the term against the place
    /// suggestions it is reported beside.
    pub named_share: f64,
}

/// One refinement of a query: the span of the caller's text that names a word
/// only in part, and the catalog word it completes to — the modeled
/// `QueryRefinement`.
#[derive(Debug, Clone)]
pub struct Refinement {
    /// `QueryRefinement$OriginalTerm`: the span AS THE CALLER TYPED IT.
    pub original_term: String,
    /// `QueryRefinement$RefinedTerm`: the word to use in its place.
    pub refined_term: String,
    /// `QueryRefinement$StartIndex`: the first char of the original term.
    pub start_index: i32,
    /// `QueryRefinement$EndIndex`: one past its last char.
    pub end_index: i32,
}

// ---------------------------------------------------------------------------
// The catalog records
// ---------------------------------------------------------------------------

/// The NAME text of one address, as one language writes it: the overrides a
/// [`language variant`] applies to the record's own text.
///
/// Only name-valued components appear here. A code (`CountryCode2`, a region
/// code), a postal code and an address number are the same string in every
/// language, so no language renames them.
///
/// [`language variant`]: AddressRecord::names_by_language
#[derive(Debug, Clone, Default)]
pub struct AddressNames {
    pub country_name: Option<String>,
    pub region_name: Option<String>,
    /// The sub-region's bare name as this language writes it. A localized name
    /// carries whatever division word that language spells out, so it REPLACES
    /// the default's [`AddressRecord::sub_region_division`] rather than taking it
    /// over.
    pub sub_region_name: Option<String>,
    pub locality: Option<String>,
    pub district: Option<String>,
    pub street: Option<String>,
}

impl AddressNames {
    /// The names this variant gives, named by the member they override — used to
    /// index a record by its text in EVERY language it holds.
    fn given(&self) -> impl Iterator<Item = &str> {
        [
            self.country_name.as_deref(),
            self.region_name.as_deref(),
            self.sub_region_name.as_deref(),
            self.locality.as_deref(),
            self.district.as_deref(),
            self.street.as_deref(),
        ]
        .into_iter()
        .flatten()
    }
}

/// The language one request's results are rendered in: the `Language` it named,
/// and the free-form query it matched records by, where it sent one.
///
/// `Language` is "a list of BCP 47 compliant language codes for the results to be
/// rendered in", so a request that names one renders every result's text in it.
/// A request that names NONE still asked for a place by SOME name: it typed the
/// name one language gives the place, and that name is the display name of the
/// result it gets back, so the place's own name is rendered in the language the
/// query named it in. Only a request that neither names a language nor names the
/// place by a name of another language leaves a result in "the default language
/// for the entry".
///
/// An operation that resolves records by position or by id carries no query, so
/// its results are rendered in the language asked for, or the entry's own.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResultLanguage<'a> {
    /// The request's `Language` member, where it set one.
    requested: Option<&'a str>,
    /// The normalized tokens of the free-form query the request matched records
    /// by, empty for a request that sent none.
    query: &'a [String],
}

impl<'a> ResultLanguage<'a> {
    /// The rendering for a request that matched records by a free-form query,
    /// tokenized by [`normalize_tokens`].
    pub fn matched(requested: Option<&'a str>, query: &'a [String]) -> Self {
        Self { requested, query }
    }

    /// The `Language` the request named, which every piece of an entry's text
    /// other than the place's own name is rendered in.
    fn requested(&self) -> Option<&'a str> {
        self.requested
    }
}

/// A request that named no language renders results in the language asked for by
/// nothing but the entry's own text — the rendering an operation with no
/// free-form query to match a name against reports.
impl<'a> From<Option<&'a str>> for ResultLanguage<'a> {
    fn from(requested: Option<&'a str>) -> Self {
        Self {
            requested,
            query: &[],
        }
    }
}

/// The variant of `table` a requested BCP 47 language tag selects, with the tag
/// the catalog spells it under, or `None` when the entry holds no text in that
/// language — in which case "data will be returned in the default language for the
/// entry" (`ReverseGeocodeRequest$Language`).
///
/// The match is RFC 4647 "lookup": the whole requested tag first, then
/// progressively shorter prefixes of it cut at a subtag boundary, so `uk-UA`
/// selects an entry's `uk` text. Tags are compared case-insensitively, as BCP 47
/// defines them to be.
fn lookup_language<'a, T>(
    table: &'a BTreeMap<String, T>,
    requested: Option<&str>,
) -> Option<(&'a str, &'a T)> {
    let requested = requested?;
    let mut candidate = requested;
    loop {
        if let Some((tag, value)) = table
            .iter()
            .find(|(tag, _)| tag.eq_ignore_ascii_case(candidate))
        {
            return Some((tag.as_str(), value));
        }
        // No subtag left to drop: the requested language matches nothing in the table.
        let cut = candidate.rfind('-')?;
        candidate = &candidate[..cut];
    }
}

/// A place's address, as every operation that reports an `Address` renders it.
///
/// The `Label` is NOT stored: it is assembled from these components on the way out
/// ([`assemble_label`]), which is what `Address$Label` documents it to be.
#[derive(Debug, Clone)]
pub struct AddressRecord {
    pub country_code2: String,
    pub country_code3: String,
    pub country_name: String,
    pub region_code: String,
    pub region_name: String,
    /// The sub-region's NAME, bare: `Address$SubRegion$Name` is "name for the
    /// county or sub-region", so it holds what the area is CALLED and not the
    /// generic division word a display title writes beside it — that word is
    /// [`Self::sub_region_division`], and it reaches a response through the
    /// `Title`/`Label` of a place that IS this sub-region, and through the
    /// component itself only under administrative naming ([`AddressNaming`]).
    pub sub_region_name: String,
    /// The administrative division word the sub-region's display name carries
    /// beside its bare name ("County" for a US county), or empty where the
    /// language writes none. Reported as part of the sub-region's name under
    /// administrative naming, never as a component of its own.
    pub sub_region_division: String,
    pub locality: String,
    pub district: Option<String>,
    pub postal_code: String,
    pub street: Option<String>,
    pub address_number: Option<String>,
    /// The streets that cross where this address is, in the order the crossing
    /// is written: "name of the streets in the intersection"
    /// (`Address$Intersection`).
    ///
    /// An address AT a crossing names them instead of a street and a number; a
    /// street address names none of them ([`PlaceRecord::is_intersection`]).
    pub intersection: Vec<String>,
    /// The secondary designators this address carries, finest identifier last:
    /// "components that correspond to secondary identifiers on an Address.
    /// Secondary address components include information such as Suite or Unit
    /// Number, Building, or Floor" (`Address$SecondaryAddressComponents`).
    ///
    /// An address that names none is a MAIN address; one that names any is a
    /// secondary address of the main address its other components name
    /// ([`AddressRecord::names_same_street_address`]).
    pub secondary_address_components: Vec<SecondaryAddressComponentRecord>,
    /// The BCP 47 language this record's OWN text is written in: "the default
    /// language for the entry" the per-operation `Language` member falls back to,
    /// and the language reported as the street components' `Language`.
    pub language: String,
    /// This entry's name text in other languages, keyed by BCP 47 language tag —
    /// what a request's `Language` selects ("a list of BCP 47 compliant language
    /// codes for the results to be rendered in"), with [`Self::language`] as the
    /// fallback.
    ///
    /// A variant RENAMES a component this record holds; it never adds one, so a
    /// record that names no locality has no locality in any language.
    pub names_by_language: BTreeMap<String, AddressNames>,
}

impl AddressRecord {
    /// This address as one language writes it: the variant the requested BCP 47
    /// tag selects applied over the record's own text, with [`Self::language`] set
    /// to the language the result is actually rendered in.
    ///
    /// With no language asked for — or none this entry holds text in — the record
    /// answers in its own language, which is what `Language` documents ("if there
    /// is no data for the result in the requested language, data will be returned
    /// in the default language for the entry").
    pub fn rendered_in(&self, language: Option<&str>) -> Self {
        let Some((tag, names)) = lookup_language(&self.names_by_language, language) else {
            return self.clone();
        };
        // A variant renames what this record HOLDS: an override of a component
        // the record leaves empty is not applied, so no language adds a component
        // the place does not have.
        let renamed = |current: &str, localized: Option<&String>| match localized {
            Some(localized) if !current.is_empty() => localized.clone(),
            _ => current.to_string(),
        };
        let optional = |current: &Option<String>, localized: Option<&String>| match localized {
            Some(localized) if current.is_some() => Some(localized.clone()),
            _ => current.clone(),
        };
        let sub_region_name = renamed(&self.sub_region_name, names.sub_region_name.as_ref());
        Self {
            country_name: renamed(&self.country_name, names.country_name.as_ref()),
            region_name: renamed(&self.region_name, names.region_name.as_ref()),
            sub_region_division: if sub_region_name == self.sub_region_name {
                self.sub_region_division.clone()
            } else {
                // The localized name carries its own division word, if that
                // language writes one at all.
                String::new()
            },
            sub_region_name,
            locality: renamed(&self.locality, names.locality.as_ref()),
            district: optional(&self.district, names.district.as_ref()),
            street: optional(&self.street, names.street.as_ref()),
            language: tag.to_string(),
            ..self.clone()
        }
    }

    /// The sub-region's DISPLAY name: its bare [`Self::sub_region_name`] with the
    /// administrative division word its title carries, where it has one. Used to
    /// name a place that IS this sub-region, and as the `SubRegion` component only
    /// where the request asks for administrative names ([`AddressNaming`]) — by
    /// default that component is the name alone, as the model documents it.
    pub fn sub_region_display(&self) -> String {
        if self.sub_region_name.is_empty() || self.sub_region_division.is_empty() {
            return self.sub_region_name.clone();
        }
        format!("{} {}", self.sub_region_name, self.sub_region_division)
    }

    /// This address as the modeled `Address` structure, with the assembled `Label`
    /// the place computed and the street split into `StreetComponents`.
    ///
    /// A component this catalog does not hold is ABSENT, not an empty string:
    /// every `Address` member is optional, so "this place has no postal code" is a
    /// missing member and `""` would be a postal code of no characters.
    pub fn to_modeled(&self, label: String) -> Address {
        let present = |value: &str| (!value.is_empty()).then(|| value.to_string());
        let country = Country {
            code2: present(&self.country_code2),
            code3: present(&self.country_code3),
            name: present(&self.country_name),
        };
        let region = Region {
            code: present(&self.region_code),
            name: present(&self.region_name),
        };
        let sub_region = SubRegion {
            code: None,
            name: present(&self.sub_region_name),
        };
        Address {
            label: present(&label),
            country: (country.code2.is_some() || country.name.is_some()).then_some(country),
            region: (region.code.is_some() || region.name.is_some()).then_some(region),
            sub_region: sub_region.name.is_some().then_some(sub_region),
            locality: present(&self.locality),
            district: self.district.clone(),
            postal_code: present(&self.postal_code),
            street: self.street.clone(),
            street_components: self.street_components_modeled(),
            intersection: self.intersection_modeled(),
            address_number: self.address_number.clone(),
            secondary_address_components: self.secondary_address_components_modeled(),
            ..Address::default()
        }
    }

    /// `Address.StreetComponents` — "Components of the street" — parsed out of the
    /// street name: the base name, the street type and the side of the base name
    /// the regional convention places it on (after it in English, before it in
    /// French), the separator between them, and the directional prefix or suffix
    /// that is not part of the base name.
    pub fn street_components_modeled(&self) -> Option<Vec<StreetComponents>> {
        let street = self.street.as_deref().filter(|street| !street.is_empty())?;
        let mut words: Vec<&str> = street.split_whitespace().collect();
        let normalized = |word: &str| normalize_tokens(word).join("");

        let mut prefix = None;
        let mut suffix = None;
        if words.len() > 1 && is_directional(&normalized(words[0])) {
            prefix = Some(words.remove(0).to_string());
        }
        if words.len() > 1 && words.last().is_some_and(|word| is_directional(&normalized(word))) {
            suffix = words.pop().map(str::to_string);
        }

        let mut street_type = None;
        let mut type_placement = None;
        if words.len() > 1 && words.last().is_some_and(|word| is_street_type(&normalized(word))) {
            street_type = words.pop().map(str::to_string);
            type_placement = Some(TYPE_PLACEMENT_AFTER.to_string());
        } else if words.len() > 1 && is_street_type(&normalized(words[0])) {
            street_type = Some(words.remove(0).to_string());
            type_placement = Some(TYPE_PLACEMENT_BEFORE.to_string());
        }

        let base_name = words.join(" ");
        // The modeled `TypeSeparator` is `""` or `" "`; this catalog's street
        // names separate the type from the base name with a space.
        let type_separator = street_type.as_ref().map(|_| " ".to_string());
        Some(vec![StreetComponents {
            base_name: (!base_name.is_empty()).then_some(base_name),
            r#type: street_type,
            type_placement,
            type_separator,
            prefix,
            suffix,
            direction: None,
            language: (!self.language.is_empty()).then(|| self.language.clone()),
        }])
    }

    /// The texts a `GeocodeQueryComponents` member may match against, named by that
    /// member. A component the catalog does not carry matches nothing — an absent
    /// component holds no text, so it cannot answer a query word.
    ///
    /// A component is matchable by EVERY name the entry holds for it: its own text,
    /// the text of each language variant, and — for the sub-region — both its bare
    /// name and the display name its division word makes, so a caller may name the
    /// county either way.
    pub fn component_texts(&self, component: &str) -> Vec<String> {
        let mut texts: Vec<String> = self.component_texts_of(self, component);
        if component == "SubRegion" {
            texts.push(self.sub_region_display());
        }
        for tag in self.names_by_language.keys() {
            let localized = self.rendered_in(Some(tag));
            texts.extend(self.component_texts_of(&localized, component));
            if component == "SubRegion" {
                texts.push(localized.sub_region_display());
            }
        }
        texts.retain(|text| !text.is_empty());
        texts.sort();
        texts.dedup();
        texts
    }

    /// The text ONE rendering of this address holds for a component.
    fn component_texts_of(&self, rendered: &Self, component: &str) -> Vec<String> {
        let texts: Vec<&str> = match component {
            "Country" => vec![
                rendered.country_code2.as_str(),
                rendered.country_code3.as_str(),
                rendered.country_name.as_str(),
            ],
            "Region" => vec![rendered.region_code.as_str(), rendered.region_name.as_str()],
            "SubRegion" => vec![rendered.sub_region_name.as_str()],
            "Locality" => vec![rendered.locality.as_str()],
            "District" => rendered.district.as_deref().into_iter().collect(),
            "Street" => rendered.street.as_deref().into_iter().collect(),
            "AddressNumber" => rendered.address_number.as_deref().into_iter().collect(),
            "PostalCode" => vec![rendered.postal_code.as_str()],
            _ => Vec::new(),
        };
        texts
            .into_iter()
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// How well a supplied structured component answers this address's own
    /// component, or `None` when it does not answer it at all.
    pub fn component_affinity(&self, component: &str, value: &str) -> Option<f64> {
        component_affinity(&self.component_texts(component), value)
    }

    /// `[address number] [street][ secondary designators]`, the street line of a
    /// postal address, or `None` when the address names no street.
    ///
    /// A secondary address writes its designators on the street line, after the
    /// number and street they identify a part of, which is what the regional
    /// postal rules `Address$Label` is assembled "according to" put there.
    fn street_line(&self) -> Option<String> {
        let Some(street) = self.street.as_deref().filter(|street| !street.is_empty()) else {
            // An address at a CROSSING names no street and no number of its own:
            // what stands in the street line's place is the crossing itself.
            return self.intersection_line();
        };
        let mut line = match self
            .address_number
            .as_deref()
            .filter(|number| !number.is_empty())
        {
            Some(number) => format!("{number} {street}"),
            None => street.to_string(),
        };
        for component in &self.secondary_address_components {
            line.push(' ');
            line.push_str(&component.written());
        }
        Some(line)
    }
}

/// How well a supplied structured component answers the texts an address holds for
/// that component, or `None` when it answers none of them: the best score any one
/// of them gives, under [`text_affinity`].
///
/// The texts are passed in rather than read here, so a caller comparing several
/// components of one address reads each component's texts once
/// ([`AddressRecord::component_texts`] renders every language variant the entry
/// holds).
fn component_affinity(held: &[String], value: &str) -> Option<f64> {
    let wanted = normalize_tokens(value);
    if wanted.is_empty() {
        return None;
    }
    held.iter()
        .filter_map(|text| text_affinity(&normalize_tokens(text), &wanted))
        .fold(None, |best: Option<f64>, score| {
            Some(best.map_or(score, |best| best.max(score)))
        })
}

/// The assembled `Address$Label`: "Assembled address value built out of the address
/// components, according to the regional postal rules. This is the correctly
/// formatted address", led by the place's own `name` where it has one, as a point
/// of interest does.
///
/// Two conventions, chosen by the address's country:
///
/// * US — the state abbreviation and the ZIP code ride the settlement line:
///   `[name, ][number street, ]settlement, STATE[ ZIP], country`. The ZIP belongs
///   to a street address, so a city reads "Seattle, WA, United States" while an
///   address in it reads "400 Broad St, Seattle, WA 98109, United States".
/// * Elsewhere — the postal code precedes the settlement, and the region is named
///   only where the address has no street line:
///   `[name, ][number street, ][postal ]settlement, country`.
///
/// Either convention skips a component the address does not hold rather than
/// rendering it empty, so a place reads at its OWN level: a country as "France", a
/// sub-region as "King County, WA, United States" — a place that IS the sub-region
/// is named by the sub-region's DISPLAY name ([`AddressRecord::sub_region_display`]),
/// division word and all, while the `SubRegion` component itself stays the bare
/// name the model documents. The district is part of the label only for a place
/// that IS a district — for a business or an address it is finer detail than the
/// postal address needs.
fn assemble_label(address: &AddressRecord, name: Option<&str>, place_type: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        parts.push(name.to_string());
    }
    let street_line = address.street_line();
    if let Some(line) = street_line.clone() {
        parts.push(line);
    }

    // The settlement: the finest level at or above this place's own granularity
    // that the address names, below the region.
    let mut settlement: Vec<String> = Vec::new();
    if place_type == PLACE_TYPE_DISTRICT {
        settlement.extend(address.district.clone());
    }
    settlement.extend(
        [address.locality.clone(), address.sub_region_display()]
            .into_iter()
            .find(|level| !level.is_empty()),
    );
    settlement.retain(|level| !level.is_empty());

    let us_style = address.country_code2 == "US";
    let settlement_line = if us_style {
        // Beside a finer level the region is written as its code, as its full name
        // where the region is the finest level the address names.
        let region = if settlement.is_empty() {
            address.region_name.as_str()
        } else {
            address.region_code.as_str()
        };
        let mut line = settlement
            .iter()
            .map(String::as_str)
            .chain([region])
            .filter(|level| !level.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        if street_line.is_some() && !address.postal_code.is_empty() && !line.is_empty() {
            line = format!("{line} {}", address.postal_code);
        }
        line
    } else if street_line.is_some() && !address.postal_code.is_empty() && !settlement.is_empty() {
        format!("{} {}", address.postal_code, settlement.join(", "))
    } else {
        settlement
            .iter()
            .map(String::as_str)
            .chain([address.region_name.as_str()])
            .filter(|level| !level.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !settlement_line.is_empty() {
        parts.push(settlement_line);
    }
    if !address.country_name.is_empty() {
        parts.push(address.country_name.clone());
    }
    parts.join(", ")
}

/// One of a place's categories: the modeled `Category`.
#[derive(Debug, Clone)]
pub struct CategoryRecord {
    pub id: String,
    pub name: String,
    pub primary: bool,
}

/// What a place IS under one political view: the handle that identifies the place
/// as that view attributes it, and the address that attribution gives it.
///
/// A view-attributed place is a record in its own right — "the political view
/// applies to the results of the request to represent unresolved territorial
/// claims through the point of view of the specified country" (`CountryCode`) — so
/// it carries its OWN handle beside its own address, and a client that persists,
/// de-duplicates or re-reads a handle keeps the two attributions of a disputed
/// place apart.
#[derive(Debug, Clone)]
pub struct PoliticalAttribution {
    /// The opaque handle of the place AS ATTRIBUTED under this view: a handle of
    /// the same token class as every other ([`synthesize_place_id`]), distinct
    /// from the record's default-view [`PlaceRecord::place_id`].
    pub place_id: String,
    pub address: AddressRecord,
}

/// A place's time zone: the modeled `TimeZone`.
///
/// The record keeps ONE reading of where the zone sits — how far it is from UTC,
/// signed the way a civil offset is written — and both reported members are
/// projected from it ([`utc_offset_modeled`]), so the text and the number can
/// never describe two different offsets.
#[derive(Debug, Clone)]
pub struct TimeZoneRecord {
    pub name: String,
    /// Seconds from UTC, negative west of Greenwich.
    pub offset_from_utc_seconds: i64,
}

/// The widest an offset from UTC is: no zone is more than 14 hours from UTC,
/// which is as much as the `±HH:MM` spelling the modeled `Offset` carries holds
/// (`SensitiveString`, `len 0..6`).
const MAX_UTC_OFFSET_SECONDS: i64 = 14 * 3_600;

/// The two modeled `TimeZone` members that spell ONE offset from UTC, for a zone
/// sitting `offset_from_utc_seconds` from it: `(Offset, OffsetSeconds)`.
///
/// The two members carry the offset the two ways the model declares them, which is
/// why the pair is projected in one place. `Offset` is the whole reading, sign
/// included, in the civil `±HH:MM` spelling its length holds (`len 0..6`).
/// `OffsetSeconds` targets `DurationSeconds` and declares `range(min: 0)`, so it
/// carries the MAGNITUDE of that reading and the sign is read from the text beside
/// it — a count of seconds the member's own range refuses is not a reading of
/// anything.
///
/// A reading wider than any zone's ([`MAX_UTC_OFFSET_SECONDS`]) is held to that
/// width, so both members stay inside their modeled forms whatever a record holds.
#[must_use]
pub fn utc_offset_modeled(offset_from_utc_seconds: i64) -> (String, i64) {
    let magnitude = offset_from_utc_seconds
        .saturating_abs()
        .min(MAX_UTC_OFFSET_SECONDS);
    let sign = if offset_from_utc_seconds < 0 { '-' } else { '+' };
    let hours = magnitude / 3_600;
    let minutes = (magnitude % 3_600) / 60;
    (format!("{sign}{hours:02}:{minutes:02}"), magnitude)
}

/// One place in the catalog — the single source of truth every operation projects.
#[derive(Debug, Clone)]
pub struct PlaceRecord {
    /// The place's opaque handle: a property OF THE PLACE the place data carries
    /// on the record's own row ([`PlaceRecord::with_place_id`]), the same way the
    /// row carries its title, its address and its position, and
    /// [`synthesize_place_id`] only where the data names none.
    pub place_id: String,
    /// A `PlaceType` enum value.
    pub place_type: String,
    pub title: String,
    /// The place's other names — a name in another language, or the name it is
    /// commonly searched by. A place is findable by ANY of its names, so a query
    /// in one language answers with the record written in another.
    pub alternate_names: Vec<String>,
    /// The place's OWN name as other languages write it, keyed by BCP 47 language
    /// tag: what a request's `Language` selects for the `Title` ("the localized
    /// display name of this result item based on request parameter language"),
    /// with the name in [`AddressRecord::language`] as the fallback.
    ///
    /// A place is findable by every one of these too, the way it is by its
    /// [`Self::alternate_names`].
    pub titles_by_language: BTreeMap<String, String>,
    pub address: AddressRecord,
    /// The attribution this place carries under a political view, keyed by the
    /// view's alpha-3 country code: "the political view applies to the results of
    /// the request to represent unresolved territorial claims through the point of
    /// view of the specified country" (`CountryCode`). A place over which no
    /// claim is unresolved carries none of these, so every view reports the same
    /// [`Self::address`].
    pub political_attributions: BTreeMap<String, PoliticalAttribution>,
    /// `[longitude, latitude]`, WGS 84, as the modeled `Position` orders them, at
    /// the precision the service reports a coordinate to
    /// ([`COORDINATE_DECIMALS`]).
    pub position: [f64; 2],
    /// The box enclosing the geometric shape this place covers: `[west, south,
    /// east, north]`, as the modeled `BoundingBox` orders them.
    ///
    /// It is this place's OWN extent — an area's real bounding box, a point
    /// feature's viewport ([`point_view`]) — so it is neither derived from the
    /// place's `PlaceType` nor symmetric about [`Self::position`].
    pub map_view: [f64; 4],
    pub categories: Vec<CategoryRecord>,
    pub food_types: Vec<String>,
    pub business_chains: Vec<String>,
    pub phones: Vec<String>,
    pub websites: Vec<String>,
    /// `OpeningHours$Display` lines.
    pub opening_hours: Vec<String>,
    pub access_points: Vec<[f64; 2]>,
    pub time_zone: Option<TimeZoneRecord>,
    /// The third-party suppliers' identifiers for this place, carried on the
    /// record's own row the way its contacts are ([`CrossReferenceRecord`]). A
    /// place the place data names no supplier reference for carries none.
    pub cross_references: Vec<CrossReferenceRecord>,
    /// The normalized tokens free-form text queries match against, derived from the
    /// record's own text by [`index_terms`].
    pub search_terms: Vec<String>,
    /// The normalized tokens a partially typed query is completed against, derived
    /// from the text this record REPORTS by [`text_terms`].
    pub completion_terms: Vec<String>,
    /// How many OTHER records of the catalog this place's extent covers, computed
    /// once when the catalog is seeded.
    ///
    /// It is a measure of how much this place anchors: a well-known city holds
    /// landmarks, addresses and districts, while its lesser-known homonym holds
    /// nothing. Used ONLY to order two places a query matched equally well and
    /// that are equally near the request's reference position — the order in which
    /// a client expects the better-known of two same-named places first. Never
    /// reported.
    pub places_covered: usize,
}

impl PlaceRecord {
    /// A catalog record for `title` at `position`.
    ///
    /// The record's `MapView` starts as the viewport of a POINT feature
    /// ([`point_view`]); a place with real area carries its own box instead, named
    /// beside it with [`Self::with_map_view`].
    fn new(
        title: &str,
        place_type: &str,
        position: [f64; 2],
        address: AddressRecord,
    ) -> Self {
        let position = coordinate_pair(position);
        Self {
            place_id: synthesize_place_id(title, position),
            place_type: place_type.to_string(),
            title: title.to_string(),
            alternate_names: Vec::new(),
            titles_by_language: BTreeMap::new(),
            address,
            political_attributions: BTreeMap::new(),
            position,
            map_view: coordinate_box(point_view(position)),
            categories: Vec::new(),
            food_types: Vec::new(),
            business_chains: Vec::new(),
            phones: Vec::new(),
            websites: Vec::new(),
            opening_hours: Vec::new(),
            access_points: Vec::new(),
            time_zone: None,
            cross_references: Vec::new(),
            search_terms: Vec::new(),
            completion_terms: Vec::new(),
            places_covered: 0,
        }
    }

    /// The opaque handle the place data carries for this place, named on the
    /// record's own row beside its title, its address and its position.
    ///
    /// A handle is a property OF THE PLACE — it belongs to the place record, not
    /// to the call that reported it — so every operation that projects the record
    /// hands out this one handle whatever the request asked for, and GetPlace
    /// resolves it back to the record. A row that names none keeps the handle
    /// [`synthesize_place_id`] derived for it, so every handle stays in one token
    /// class.
    fn with_place_id(mut self, place_id: &str) -> Self {
        self.place_id = place_id.to_string();
        self
    }

    /// The box enclosing the area this place covers, as `[west, south, east,
    /// north]`: the geometry of a feature with real extent — a district, a
    /// settlement, a county, a state, a country — which is neither square nor
    /// centred on the place's own position.
    fn with_map_view(mut self, map_view: [f64; 4]) -> Self {
        self.map_view = coordinate_box(map_view);
        self
    }

    /// The place's other names: see [`PlaceRecord::alternate_names`].
    fn with_alternate_names(mut self, names: &[&str]) -> Self {
        self.alternate_names = names.iter().map(|name| (*name).to_string()).collect();
        self
    }

    /// The place's own name in other languages, as `(BCP 47 tag, name)` pairs:
    /// see [`PlaceRecord::titles_by_language`].
    fn with_localized_titles(mut self, titles: &[(&str, &str)]) -> Self {
        self.titles_by_language = titles
            .iter()
            .map(|(tag, name)| ((*tag).to_string(), (*name).to_string()))
            .collect();
        self
    }

    /// The attribution this place carries under one political view, named by that
    /// view's alpha-3 country code: see [`PlaceRecord::political_attributions`].
    ///
    /// The attribution's handle is the one [`synthesize_political_place_id`]
    /// derives for the place under that view, which is what a row whose place data
    /// names no handle for its view-attributed self carries.
    fn with_political_attribution(self, view: &str, address: AddressRecord) -> Self {
        let place_id = synthesize_political_place_id(&self.title, self.position, view);
        self.with_political_attribution_named(view, &place_id, address)
    }

    /// As [`Self::with_political_attribution`], for a view whose attribution the
    /// place data names its own handle for — the handle belonging to the place as
    /// that view attributes it, named on the row beside that view's address the way
    /// [`Self::with_place_id`] names the default view's.
    fn with_political_attribution_named(
        mut self,
        view: &str,
        place_id: &str,
        address: AddressRecord,
    ) -> Self {
        self.political_attributions.insert(
            view.to_string(),
            PoliticalAttribution {
                place_id: place_id.to_string(),
                address,
            },
        );
        self
    }

    /// Categories, the first of which is the place's primary one.
    fn with_categories(mut self, categories: &[(&str, &str)]) -> Self {
        self.categories = categories
            .iter()
            .enumerate()
            .map(|(rank, (id, name))| CategoryRecord {
                id: (*id).to_string(),
                name: (*name).to_string(),
                primary: rank == 0,
            })
            .collect();
        self
    }

    /// Food types, the first of which is the place's primary one.
    fn with_food_types(mut self, food_types: &[&str]) -> Self {
        self.food_types = food_types.iter().map(|name| (*name).to_string()).collect();
        self
    }

    fn with_business_chains(mut self, chains: &[&str]) -> Self {
        self.business_chains = chains.iter().map(|name| (*name).to_string()).collect();
        self
    }

    fn with_contacts(mut self, phones: &[&str], websites: &[&str]) -> Self {
        self.phones = phones.iter().map(|value| (*value).to_string()).collect();
        self.websites = websites.iter().map(|value| (*value).to_string()).collect();
        self
    }

    fn with_opening_hours(mut self, display: &[&str]) -> Self {
        self.opening_hours = display.iter().map(|line| (*line).to_string()).collect();
        self
    }

    fn with_access_points(mut self, access_points: &[[f64; 2]]) -> Self {
        self.access_points = access_points
            .iter()
            .map(|point| coordinate_pair(*point))
            .collect();
        self
    }

    /// The place's time zone, named as one of this module's `(name, seconds from
    /// UTC)` zone constants.
    fn in_time_zone(mut self, zone: (&str, i64)) -> Self {
        self.time_zone = Some(TimeZoneRecord {
            name: zone.0.to_string(),
            offset_from_utc_seconds: zone.1,
        });
        self
    }

    /// The place's OWN name, for a place that has one: a point of interest is a
    /// named business or landmark. An address or an administrative area has no
    /// name of its own — what names it is its assembled address label.
    pub fn name(&self) -> Option<&str> {
        (self.place_type == PLACE_TYPE_POINT_OF_INTEREST).then_some(self.title.as_str())
    }

    /// The place's own name as one request renders it: the localized name the tag
    /// that request resolves to selects ([`PlaceRecord::name_language`]), or the
    /// record's own where it holds none in that language.
    pub fn name_in<'a>(&'a self, language: ResultLanguage<'a>) -> Option<&'a str> {
        self.name()?;
        Some(self.title_rendered_in(language))
    }

    /// This place's OWN name as one request renders it, whatever the place's type:
    /// the localized name the tag that request resolves to selects
    /// ([`PlaceRecord::name_language`]), or the record's own where it holds none in
    /// that language.
    ///
    /// Unlike [`PlaceRecord::name_in`] this is the name of a place of ANY type —
    /// what the record calls the place, rather than the name that LEADS a postal
    /// label — so it is also the name an address or an administrative area is
    /// pronounced by ([`pronunciation`]) even though its reported `Title` is the
    /// assembled label naming it.
    pub fn title_rendered_in<'a>(&'a self, language: ResultLanguage<'a>) -> &'a str {
        lookup_language(&self.titles_by_language, self.name_language(language))
            .map_or(self.title.as_str(), |(_, localized)| localized.as_str())
    }

    /// The BCP 47 language tag this place's own name is rendered under for one
    /// request: the `Language` it named, and otherwise the language that request's
    /// query named the place in ([`PlaceRecord::name_language_named_by`]).
    pub fn name_language<'a>(&'a self, language: ResultLanguage<'a>) -> Option<&'a str> {
        language
            .requested()
            .or_else(|| self.name_language_named_by(language.query))
    }

    /// The language a free-form query named this place in: the BCP 47 tag of the
    /// localized name the query names BETTER than any name the entry writes in its
    /// own language, or `None` when none of them does — in which case the query
    /// called the place what the entry itself calls it, or named no name of it at
    /// all.
    ///
    /// How much of a name a query names is [`named_share`]. The strictly-better
    /// test is what keeps a query that names the entry's own name as well as
    /// another language's answering in the entry's own — a query naming one word
    /// several languages spell the same way names no language in particular.
    pub fn name_language_named_by(&self, query_tokens: &[String]) -> Option<&str> {
        let own = std::iter::once(self.title.as_str())
            .chain(self.alternate_names.iter().map(String::as_str))
            .map(|name| named_share(name, query_tokens))
            .fold(0.0_f64, f64::max);
        self.titles_by_language
            .iter()
            .map(|(tag, localized)| (tag.as_str(), named_share(localized, query_tokens)))
            .filter(|(_, share)| *share > own)
            .max_by(|left, right| left.1.total_cmp(&right.1))
            .map(|(tag, _)| tag)
    }

    /// Every name this place is KNOWN by: its own title, its localized titles and
    /// its alternate names.
    ///
    /// Unlike [`PlaceRecord::name`], which is the name that LEADS a postal label
    /// and so belongs to a point of interest alone, these are the names a query
    /// may call the place by — a locality's name is its own name too, even though
    /// its label does not repeat it.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.title.as_str())
            .chain(self.alternate_names.iter().map(String::as_str))
            .chain(self.titles_by_language.values().map(String::as_str))
    }

    /// The names a postal label may lead with: a point of interest's own name, in
    /// every language it holds one, and its alternates.
    fn label_names(&self) -> Vec<&str> {
        match self.name() {
            Some(name) => std::iter::once(name)
                .chain(self.alternate_names.iter().map(String::as_str))
                .chain(self.titles_by_language.values().map(String::as_str))
                .collect(),
            None => Vec::new(),
        }
    }

    /// This place's address under a political view: the attribution that view
    /// gives it, or its default attribution when that view leaves it unchanged
    /// (which is every view, for a place no claim is unresolved over).
    pub fn address_in(&self, political_view: Option<&str>) -> &AddressRecord {
        self.attribution_in(political_view)
            .map_or(&self.address, |attribution| &attribution.address)
    }

    /// This place's handle under a political view: the handle of the place AS THAT
    /// VIEW ATTRIBUTES IT, and the record's own where the view leaves the place
    /// unchanged (which is every view, for a place no claim is unresolved over).
    ///
    /// A handle identifies the result a client got, so a result served under a view
    /// that reattributes the place carries that attribution's handle rather than
    /// the default view's: the two attributions of a disputed place are distinct
    /// records, each resolvable on its own handle.
    pub fn place_id_in(&self, political_view: Option<&str>) -> &str {
        self.attribution_in(political_view)
            .map_or(self.place_id.as_str(), |attribution| {
                attribution.place_id.as_str()
            })
    }

    /// The attribution a political view gives this place, or `None` when that view
    /// leaves the place as its default attribution records it.
    fn attribution_in(&self, political_view: Option<&str>) -> Option<&PoliticalAttribution> {
        political_view.and_then(|view| self.political_attributions.get(view))
    }

    /// This place's address under a political view, rendered in the requested
    /// language: the ONE place a reported `Address` is resolved from.
    pub fn address_rendered_in(
        &self,
        political_view: Option<&str>,
        language: ResultLanguage<'_>,
    ) -> AddressRecord {
        self.address_in(political_view).rendered_in(language.requested())
    }

    /// This place's assembled address label: see [`assemble_label`].
    pub fn assembled_label(&self) -> String {
        self.assembled_label_in(None, ResultLanguage::default())
    }

    /// This place's assembled address label under a political view, rendered in
    /// the requested language — led, for a place that has a name of its own, by
    /// that name as this request renders it.
    pub fn assembled_label_in<'a>(
        &'a self,
        political_view: Option<&str>,
        language: ResultLanguage<'a>,
    ) -> String {
        assemble_label(
            &self.address_rendered_in(political_view, language),
            self.name_in(language),
            &self.place_type,
        )
    }

    /// `Title`: "The localized display name of this result item"
    /// (`GeocodeResultItem$Title`) — the place's own name, or, for an address or an
    /// administrative area, the assembled address label that names it. A client
    /// shows this as the single display line for the place, so a bare address
    /// component is not one.
    pub fn title_modeled(&self) -> String {
        self.title_modeled_in(None, ResultLanguage::default())
    }

    /// `Title` under a political view, rendered as this request renders text: a
    /// label that names a country names the one that view attributes the place to,
    /// and the place's own name is written in the language the request resolves to
    /// ([`PlaceRecord::name_language`]).
    pub fn title_modeled_in<'a>(
        &'a self,
        political_view: Option<&str>,
        language: ResultLanguage<'a>,
    ) -> String {
        self.name_in(language).map_or_else(
            || self.assembled_label_in(political_view, language),
            str::to_string,
        )
    }

    /// `Address`, with the assembled `Label` this place renders.
    pub fn address_modeled(&self) -> Address {
        self.address_modeled_in(None, ResultLanguage::default(), AddressNaming::default())
    }

    /// `Address` under a political view, rendered in the requested language, with
    /// its components named as the request's `AddressNamesMode` asks
    /// ([`AddressNaming`]).
    pub fn address_modeled_in<'a>(
        &'a self,
        political_view: Option<&str>,
        language: ResultLanguage<'a>,
        naming: AddressNaming<'_>,
    ) -> Address {
        self.address_rendered_in(political_view, language)
            .named(naming)
            .to_modeled(self.assembled_label_in(political_view, language))
    }

    /// Does this place COVER `position` — is the point AT this place?
    ///
    /// Two boxes answer that, because a place's own extent is "the bounding box
    /// enclosing the geometric shape (area or line) that an individual result
    /// covers": the place's `MapView`, and the viewport that frames the place's
    /// own position ([`point_view`]). An AREA is reached from anywhere inside it,
    /// and the viewport adds nothing to it. A place whose geometry is a LINE or a
    /// POINT — a street, a crossing, an address — carries a box that encloses that
    /// shape and nothing around it, so what puts a position AT it is the
    /// neighbourhood every point feature is framed with; without it a crossing
    /// could be reached only from the crossing itself.
    pub fn covers(&self, position: [f64; 2]) -> bool {
        box_contains(self.map_view, position)
            || box_contains(coordinate_box(point_view(self.position)), position)
    }

    /// `Position`, as a modeled `Position` list, at the precision the service
    /// reports a coordinate to ([`COORDINATE_DECIMALS`]).
    pub fn position_modeled(&self) -> Vec<f64> {
        coordinate_pair(self.position).to_vec()
    }

    /// `MapView`, as a modeled `BoundingBox` list, at the precision the service
    /// reports a coordinate to ([`COORDINATE_DECIMALS`]).
    pub fn map_view_modeled(&self) -> Vec<f64> {
        coordinate_box(self.map_view).to_vec()
    }

    /// `Categories`, or `None` when this place has none: the modeled list is
    /// `len 1..100`, so an empty list is not a legal value.
    pub fn categories_modeled(&self) -> Option<Vec<Category>> {
        if self.categories.is_empty() {
            return None;
        }
        Some(
            self.categories
                .iter()
                .map(|category| Category {
                    id: category.id.clone(),
                    name: category.name.clone(),
                    localized_name: Some(category.name.clone()),
                    primary: Some(category.primary),
                })
                .collect(),
        )
    }

    /// `FoodTypes`, or `None` when this place has none (modeled `len 1..100`).
    ///
    /// `Primary` singles out THE one food type the place primarily offers —
    /// "boolean which indicates if this food type is the primary offered by the
    /// place. For example, if a location serves fast food, but also dessert, he
    /// primary would likely be fast food" — so at most one entry carries it: the
    /// FIRST food type the record lists ([`Self::with_food_types`]), the same rank
    /// rule the sibling projections of `Categories` and `AccessPoints` report.
    pub fn food_types_modeled(&self) -> Option<Vec<FoodType>> {
        if self.food_types.is_empty() {
            return None;
        }
        Some(
            self.food_types
                .iter()
                .enumerate()
                .map(|(rank, name)| FoodType {
                    localized_name: name.clone(),
                    id: Some(food_type_id(name)),
                    primary: Some(rank == 0),
                })
                .collect(),
        )
    }

    /// `BusinessChains`, or `None` when this place belongs to none
    /// (modeled `len 1..100`).
    pub fn business_chains_modeled(&self) -> Option<Vec<BusinessChain>> {
        if self.business_chains.is_empty() {
            return None;
        }
        // The `Name` is the chain's name AS STORED — case-folding it would hand
        // out a name the catalog does not spell — and the `Id` is the identifier
        // derived from it ([`business_chain_id`]), the one both a reported chain
        // and a chain filter are written in.
        Some(
            self.business_chains
                .iter()
                .map(|name| BusinessChain {
                    name: Some(name.clone()),
                    id: Some(business_chain_id(name)),
                })
                .collect(),
        )
    }

    /// `Contacts`, or `None` when this place has none recorded.
    pub fn contacts_modeled(&self) -> Option<Contacts> {
        if self.phones.is_empty() && self.websites.is_empty() {
            return None;
        }
        let details = |values: &[String]| {
            if values.is_empty() {
                None
            } else {
                Some(
                    values
                        .iter()
                        .map(|value| ContactDetails {
                            label: Some(self.title.clone()),
                            value: Some(value.clone()),
                            categories: self.categories_modeled(),
                        })
                        .collect::<Vec<_>>(),
                )
            }
        };
        Some(Contacts {
            phones: details(&self.phones),
            faxes: None,
            websites: details(&self.websites),
            emails: None,
        })
    }

    /// `OpeningHours`, or `None` when this place publishes none
    /// (modeled `len 1..100`).
    pub fn opening_hours_modeled(&self) -> Option<Vec<OpeningHours>> {
        if self.opening_hours.is_empty() {
            return None;
        }
        Some(vec![OpeningHours {
            display: Some(self.opening_hours.clone()),
            open_now: None,
            components: None,
            categories: self.categories_modeled(),
        }])
    }

    /// `AccessPoints`, or `None` when this place has none recorded. Each position
    /// is reported at the precision the service reports a coordinate to
    /// ([`COORDINATE_DECIMALS`]).
    pub fn access_points_modeled(&self) -> Option<Vec<AccessPoint>> {
        if self.access_points.is_empty() {
            return None;
        }
        Some(
            self.access_points
                .iter()
                .enumerate()
                .map(|(rank, point)| AccessPoint {
                    position: Some(coordinate_pair(*point).to_vec()),
                    r#type: None,
                    primary: Some(rank == 0),
                    label: None,
                })
                .collect(),
        )
    }

    /// `TimeZone`, or `None` when this place has none recorded.
    ///
    /// Both members that report the zone's distance from UTC come from the one
    /// reading the record holds ([`utc_offset_modeled`]).
    pub fn time_zone_modeled(&self) -> Option<TimeZone> {
        self.time_zone.as_ref().map(|zone| {
            let (offset, offset_seconds) = utc_offset_modeled(zone.offset_from_utc_seconds);
            TimeZone {
                name: zone.name.clone(),
                offset: Some(offset),
                offset_seconds,
            }
        })
    }

    /// How well a free-form query matches this record, or `None` when it does not.
    ///
    /// A record matches when EVERY token of the normalized query [matches] one of
    /// the record's indexed terms. The score is the share of tokens that matched a
    /// whole term, counting an abbreviated one as half, so a query whose every token
    /// is recognized in full scores 1.0.
    ///
    /// [matches]: affinity
    pub fn text_score(&self, query_tokens: &[String]) -> Option<f64> {
        score_against(&self.search_terms, query_tokens)
    }

    /// How well a partially typed query COMPLETES to this record, or `None` when it
    /// does not complete to it. Scored like [`PlaceRecord::text_score`].
    ///
    /// The terms are the record's own reported text alone — the names it is known
    /// by and its address — and not the category vocabulary a text search also
    /// indexes: Autocomplete "completes potential places and addresses as the user
    /// types" and "enhances the efficiency and accuracy of address by completing
    /// query based on a few entered keystrokes", while it is Suggest that is
    /// documented to answer "relevant places, points of interest, query terms or
    /// search category". So a completion is always a completion of text the result
    /// itself spells, which is what lets it mark the sections that matched.
    pub fn completion_score(&self, query_tokens: &[String]) -> Option<f64> {
        score_against(&self.completion_terms, query_tokens)
    }

    /// The share of a free-form query that named this place's OWN name — its title
    /// or one of its alternate names — counting an abbreviated word as half.
    ///
    /// This is NOT the reported `MatchScore`: it ranks a place the query NAMED
    /// above a place that merely sits in an area the query named ("Washington" the
    /// city and the state, rather than every address inside them), which is the
    /// order a client asking for a place expects. A query that names none of the
    /// place's names scores 0 here and is still a match on the other terms.
    pub fn name_score(&self, query_tokens: &[String]) -> f64 {
        if query_tokens.is_empty() {
            return 0.0;
        }
        let name_terms: Vec<String> = self
            .names()
            .flat_map(normalize_tokens)
            .collect();
        let matched: f64 = query_tokens
            .iter()
            .map(|token| {
                name_terms
                    .iter()
                    .filter_map(|term| affinity(term, token))
                    .fold(0.0, f64::max)
            })
            .sum();
        matched / query_tokens.len() as f64
    }

    /// The share of this place's OWN NAME the query named: the most any one of
    /// the names it is known by ([`PlaceRecord::names`]) was named, as
    /// [`named_share`] measures it.
    ///
    /// Unlike [`PlaceRecord::name_score`], which is the share of the QUERY the
    /// names accounted for, this is the share of the NAME — so a query naming one
    /// word of a three-word name names a third of it however short the query is.
    /// It is what compares a place against the query TERMS suggested beside it,
    /// whose own names are measured the same way.
    pub fn names_named_share(&self, query_tokens: &[String]) -> f64 {
        self.names()
            .map(|name| named_share(name, query_tokens))
            .fold(0.0_f64, f64::max)
    }

    /// How well a structured query matches this record, or `None` when it answers
    /// none of the supplied components, or when one it DOES hold names another
    /// place. Scored like [`PlaceRecord::text_score`]: a component matched in full
    /// counts 1, an abbreviated one counts half.
    ///
    /// A component the address does not hold at all is a level FINER than the one
    /// this record is held at — a house number against a record that is the street
    /// itself, a street against a record that is the settlement. The place data
    /// holds that place at the coarser level and at no finer one, so the component
    /// narrows the match to what the record can answer instead of voiding it: the
    /// score is the share of the components this record RESOLVED, and the ones it
    /// did not resolve are reported by neither `MatchScores` nor `ParsedQuery`
    /// ([`PlaceRecord::explain_match`]). A component the address does hold under
    /// another name is a different place, so it still rules the record out.
    ///
    /// The components are matched against the address the request's political view
    /// attributes to this place ([`PlaceRecord::address_in`]) — the very address
    /// the response reports — so a structured query naming a component selects the
    /// records whose REPORTED address holds it.
    pub fn component_score(
        &self,
        components: &[(&str, String)],
        political_view: Option<&str>,
    ) -> Option<f64> {
        if components.is_empty() {
            return None;
        }
        let address = self.address_in(political_view);
        let mut matched = 0.0;
        let mut resolved = 0_usize;
        for (component, value) in components {
            // The texts this address holds for the component are read ONCE: they
            // answer both whether the component is held at all and how well the
            // supplied value answers it.
            let held = address.component_texts(component);
            if held.is_empty() {
                // Nothing to match against: this address carries no text for that
                // component.
                continue;
            }
            // The address names this component, and names it something else.
            let score = component_affinity(&held, value)?;
            matched += score;
            resolved += 1;
        }
        (resolved > 0).then(|| matched / resolved as f64)
    }

    /// How one geocode query matched this place, component by component: the
    /// free-form text is located inside the place's own name and address
    /// components, and every structured component the caller supplied is scored
    /// against the address component it names and echoed as parsed.
    ///
    /// The query arrives already tokenized ([`QueryTokens`]), so a request
    /// explaining its match against many candidates tokenizes it once.
    ///
    /// This is the data behind `MatchScores` ("Indicates how well the entire input
    /// matches the returned. It is equal to 1 if all input tokens are recognized
    /// and matched") and `ParsedQuery` ("Parsed components in the provided
    /// QueryText"): a component recognized in full scores 1, one recognized from a
    /// leading part of a word scores half, and a component the query never named is
    /// absent, which `MatchScore`'s modeled default reports as 0.
    ///
    /// A structured component naming a level FINER than the record is held at is
    /// not an unrecognized token: the query's text for it was read as that
    /// component and resolved to the coarser place the data holds, which is why
    /// such a result's `Overall` is 1 while that component is absent from
    /// `MatchScores.Components` and `ParsedQuery` — the behavior the recorded
    /// Geocode response carries for a house number on a street the place data
    /// holds no numbered address on ([`PlaceRecord::component_score`]).
    ///
    /// The address components are the ones of the address this request's political
    /// view attributes to the place ([`PlaceRecord::address_in`]), so the match a
    /// result explains is the match against the address that result reports. The
    /// `overall` score is NOT resolved that way: it is how much of the query the
    /// record answered at all, scored against the terms the record is indexed by
    /// ([`index_terms`]), which are the text the record REPORTS under its default
    /// attribution and hold no alternative attribution by design.
    pub fn explain_match(
        &self,
        overall: f64,
        query: &QueryTokens<'_>,
        components: &[(&'static str, String)],
        political_view: Option<&str>,
    ) -> MatchExplanation {
        let address = self.address_in(political_view);
        let mut explanation = MatchExplanation {
            overall,
            ..MatchExplanation::default()
        };
        if !query.is_empty() {
            let located_name = self
                .label_names()
                .into_iter()
                .filter_map(|name| locate(query, name))
                .max_by(|left, right| left.score.total_cmp(&right.score));
            if let Some(found) = located_name {
                explanation.title = Some(ComponentMatch {
                    component: TITLE_COMPONENT,
                    score: found.score,
                    start_index: found.start_index,
                    end_index: found.end_index,
                    value: found.value,
                    query_component: modeled_query_component(QUERY_COMPONENT_FREE_TEXT),
                });
            }
            for component in ADDRESS_COMPONENTS {
                let best = address
                    .component_texts(component)
                    .into_iter()
                    .filter_map(|text| locate(query, &text))
                    .max_by(|left, right| left.score.total_cmp(&right.score));
                if let Some(found) = best {
                    explanation.components.push(ComponentMatch {
                        component,
                        score: found.score,
                        start_index: found.start_index,
                        end_index: found.end_index,
                        value: found.value,
                        query_component: modeled_query_component(QUERY_COMPONENT_FREE_TEXT),
                    });
                }
            }
        }
        for (component, value) in components {
            let Some(score) = address.component_affinity(component, value) else {
                continue;
            };
            // The span a supplied component is parsed at points into the value
            // the request carried for THAT member, so it is measured in the
            // member's own text: the words it spells, wherever they sit in it.
            let supplied = QueryTokens::new(value);
            let Some((start_index, end_index, parsed)) = supplied.whole_span() else {
                continue;
            };
            explanation.components.push(ComponentMatch {
                component,
                score,
                start_index,
                end_index,
                value: parsed.to_string(),
                query_component: modeled_query_component(component),
            });
        }
        explanation
    }

    /// Is this place in one of `codes` (alpha-2 or alpha-3 country codes), as the
    /// request's political view attributes it?
    ///
    /// "A list of countries that all results must be in"
    /// (`AutocompleteFilter$IncludeCountries`): the country a result IS in is the
    /// country the response reports for it, which is the country of the attribution
    /// the request's view selects ([`PlaceRecord::address_in`]) — so a place a view
    /// reattributes is in that view's country and not in the one its default
    /// attribution names, and a result is never served under an attribution naming
    /// a country the request's own filter excluded.
    pub fn in_countries(&self, codes: &[String], political_view: Option<&str>) -> bool {
        let address = self.address_in(political_view);
        codes.iter().any(|code| {
            code.eq_ignore_ascii_case(&address.country_code2)
                || code.eq_ignore_ascii_case(&address.country_code3)
        })
    }

    /// Is this place's `PlaceType` one of `place_types`?
    pub fn has_place_type(&self, place_types: &[String]) -> bool {
        place_types
            .iter()
            .any(|place_type| place_type.eq_ignore_ascii_case(&self.place_type))
    }

    /// Does this place carry one of the named categories (by id or by name)?
    pub fn has_category(&self, categories: &[String]) -> bool {
        categories.iter().any(|wanted| {
            self.categories.iter().any(|category| {
                wanted.eq_ignore_ascii_case(&category.id)
                    || wanted.eq_ignore_ascii_case(&category.name)
            })
        })
    }

    /// Does this place offer one of the named food types (by id or by name)?
    ///
    /// A filter names a food type the way a result reports one: either the
    /// `LocalizedName` or the [`FoodType::Id`](food_type_id) handed out beside it.
    pub fn has_food_type(&self, food_types: &[String]) -> bool {
        self.food_types.iter().any(|offered| {
            let id = food_type_id(offered);
            food_types.iter().any(|wanted| {
                wanted.eq_ignore_ascii_case(offered) || wanted.eq_ignore_ascii_case(&id)
            })
        })
    }

    /// Does this place carry one of the named terms as a CATEGORY term — a
    /// category of what the place IS, or a food type of what it serves?
    ///
    /// "Category queries will search for places which have an entry matching the
    /// given category" (`SuggestQueryResult$QueryType`), and the entries that say
    /// what a place is to a caller searching by category are both the
    /// `Categories` it carries and the `FoodTypes` it offers — "the localized
    /// name of a food type" names a kind of place to search for the same way a
    /// category name does, and `QueryType` enumerates no third kind of term.
    pub fn has_category_term(&self, terms: &[String]) -> bool {
        self.has_category(terms) || self.has_food_type(terms)
    }

    /// Is this place's position inside `[west, south, east, north]`?
    pub fn within_bounding_box(&self, box_: [f64; 4]) -> bool {
        box_contains(box_, self.position)
    }
}

/// Is `position` inside `[west, south, east, north]`? A box whose west edge is
/// east of its east edge crosses the antimeridian.
///
/// The ONE containment test: a place's position inside a filter's box, and a
/// queried position inside a place's own extent, are the same question asked of
/// different boxes.
pub fn box_contains(box_: [f64; 4], position: [f64; 2]) -> bool {
    let [west, south, east, north] = box_;
    let [longitude, latitude] = position;
    let within_longitude = if west <= east {
        longitude >= west && longitude <= east
    } else {
        longitude >= west || longitude <= east
    };
    within_longitude && latitude >= south && latitude <= north
}

/// The version header every place handle this service hands out opens with: the
/// handle's leading bytes, which come out of [`place_id_token`] as the fixed
/// character prefix a client sees on every id.
///
/// The header is a whole number of 3-byte base64 groups, so it encodes to a prefix
/// that does not shift with the payload behind it.
const PLACE_ID_VERSION: [u8; 6] = [0x01, 0x00, 0x00, 0x00, 0x38, 0x00];

/// Bytes of per-place payload a place handle carries behind its
/// [`PLACE_ID_VERSION`] header. Header plus payload encode to a 126-character
/// token, well inside the modeled `PlaceId` `length(0, 500)`.
const PLACE_ID_PAYLOAD_BYTES: usize = 88;

/// A derived opaque `PlaceId` for a record whose row names no handle: the
/// service's version header followed by a payload derived from what the record IS
/// (its title and its position), rendered as one opaque base64url token of a fixed
/// length class.
///
/// The handle is a HANDLE: the model documents nothing about its content
/// (`SensitiveString`, `length(0, 500)`), and a client reads it as an opaque token
/// it persists, logs, de-duplicates on and hands back to GetPlace. Deriving the
/// payload from the record keeps it stable across runs, so one operation's id still
/// resolves in another, while the header and the length class make every id the
/// same shape whatever place it names.
fn synthesize_place_id(title: &str, position: [f64; 2]) -> String {
    place_id_from_seed(&format!("{title}|{:.6}|{:.6}", position[0], position[1]))
}

/// A derived opaque `PlaceId` for a place AS ATTRIBUTED under one political view,
/// where the place data names no handle for that attribution.
///
/// The view is part of what the handle names, so it is part of the seed: the
/// attributed place is a record of its own and its handle is therefore a different
/// token of the same class as the record's default-view one
/// ([`synthesize_place_id`]).
fn synthesize_political_place_id(title: &str, position: [f64; 2], view: &str) -> String {
    place_id_from_seed(&format!(
        "{title}|{:.6}|{:.6}|{view}",
        position[0], position[1]
    ))
}

/// One opaque handle of the service's token class for `seed`: the version header
/// followed by a payload derived from the seed, as one base64url token of a fixed
/// length class.
fn place_id_from_seed(seed: &str) -> String {
    let mut bytes = PLACE_ID_VERSION.to_vec();
    // The payload is longer than one digest, so it is expanded a digest at a time,
    // each block keyed by its own index.
    let mut block: u32 = 0;
    while bytes.len() < PLACE_ID_VERSION.len() + PLACE_ID_PAYLOAD_BYTES {
        let mut digest = Sha256::new();
        digest.update(seed.as_bytes());
        digest.update(block.to_be_bytes());
        bytes.extend_from_slice(&digest.finalize());
        block += 1;
    }
    bytes.truncate(PLACE_ID_VERSION.len() + PLACE_ID_PAYLOAD_BYTES);
    opaque_token(&bytes)
}

/// How well a query matches a set of indexed terms, or `None` when it does not
/// match them at all: the shared body of [`PlaceRecord::text_score`] and
/// [`PlaceRecord::completion_score`], which differ only in the terms they match
/// against.
fn score_against(terms: &[String], query_tokens: &[String]) -> Option<f64> {
    if query_tokens.is_empty() {
        return None;
    }
    let mut matched = 0.0;
    for token in query_tokens {
        matched += terms
            .iter()
            .filter_map(|term| affinity(term, token))
            .fold(f64::NAN, f64::max);
        if matched.is_nan() {
            return None;
        }
    }
    Some(matched / query_tokens.len() as f64)
}

/// How much of one of a place's NAMES a query named: the share of that name's
/// words the query accounted for, counting a word named only by its leading
/// characters, or by a standard abbreviation, as half ([`affinity`]).
///
/// Unlike [`text_affinity`], a query word the name accounts for nothing of costs
/// the name nothing — a query naming a landmark and the city around it still names
/// the landmark's name in full — and unlike [`locate`], the name's words need not
/// sit together in the query. Dividing by the NAME's length is what makes two
/// names comparable: a query naming one word of a two-word name names half of it,
/// whichever language writes it.
fn named_share(name: &str, query_tokens: &[String]) -> f64 {
    let words = normalize_tokens(name);
    if words.is_empty() || query_tokens.is_empty() {
        return 0.0;
    }
    let named: f64 = words
        .iter()
        .map(|word| {
            query_tokens
                .iter()
                .filter_map(|token| affinity(word, token))
                .fold(0.0, f64::max)
        })
        .sum();
    named / words.len() as f64
}

/// The normalized tokens of the text a record REPORTS: every name it is known by,
/// its assembled label and each component of its address.
///
/// Every LANGUAGE the entry holds text in IS indexed: a place is findable by the
/// name any language gives it, and the result then renders in the language the
/// request asked for, so a query in one language never answers with a name the
/// response does not carry.
///
/// A political view's alternative attribution is NOT indexed: a result is reported
/// under the attribution the request's view selects, and a query answered with an
/// attribution it did not ask for would name a country the response then
/// contradicts.
fn text_terms(place: &PlaceRecord) -> Vec<String> {
    let label = place.assembled_label();
    let mut sources: Vec<String> = place.names().map(str::to_string).collect();
    sources.push(label);
    sources.extend(
        [
            place.address.locality.as_str(),
            place.address.region_code.as_str(),
            place.address.region_name.as_str(),
            place.address.country_name.as_str(),
            place.address.country_code2.as_str(),
            place.address.country_code3.as_str(),
            place.address.postal_code.as_str(),
        ]
        .into_iter()
        .map(str::to_string),
    );
    // The sub-region under both the bare name the `SubRegion` component reports
    // and the display name its division word makes.
    sources.push(place.address.sub_region_name.clone());
    sources.push(place.address.sub_region_display());
    sources.extend(place.address.street.clone());
    sources.extend(place.address.district.clone());
    // Every language the entry holds text in: an entry written in one language is
    // still findable by the name another language gives it, which is what its
    // alternate names do for a place's own name.
    for names in place.address.names_by_language.values() {
        sources.extend(names.given().map(str::to_string));
    }
    normalized_terms(&sources)
}

/// The normalized tokens a record is found by: the text it reports
/// ([`text_terms`]), its categories, its food types and its business chains.
///
/// The CATEGORIES and FOOD TYPES are indexed because a category word is a query
/// term: a large part of what a text search is asked is "find me a coffee shop",
/// which names what the place IS rather than what it is called.
fn index_terms(place: &PlaceRecord) -> Vec<String> {
    let mut sources: Vec<String> = place
        .categories
        .iter()
        .flat_map(|category| [category.id.clone(), category.name.clone()])
        .collect();
    sources.extend(place.food_types.iter().cloned());
    sources.extend(place.business_chains.iter().cloned());

    let mut terms = normalized_terms(&sources);
    terms.extend(text_terms(place));
    terms.sort();
    terms.dedup();
    terms
}

/// The sorted, deduplicated normalized tokens of a set of texts.
fn normalized_terms(sources: &[String]) -> Vec<String> {
    let mut terms: Vec<String> = sources
        .iter()
        .flat_map(|source| normalize_tokens(source))
        .collect();
    terms.sort();
    terms.dedup();
    terms
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

/// The service's modeled `ValidationException`, naming the member at fault in both
/// the message and the `FieldList` the shape requires.
pub fn validation_exception(
    reason: &str,
    field: &str,
    message: impl Into<String>,
) -> ValidationException {
    validation_exception_for(reason, &[field], message)
}

/// As [`validation_exception`], for a rule that spans SEVERAL members — an
/// alternative one of which had to be set, say: each one is named in the
/// `FieldList`, because each one is a place the caller could have satisfied it.
pub fn validation_exception_for(
    reason: &str,
    fields: &[&str],
    message: impl Into<String>,
) -> ValidationException {
    let message = message.into();
    ValidationException {
        message: message.clone(),
        reason: reason.to_string(),
        field_list: fields
            .iter()
            .map(|field| ValidationExceptionField {
                name: (*field).to_string(),
                message: message.clone(),
            })
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// How a refusal is WORDED
// ---------------------------------------------------------------------------
//
// geo-places states an input-validation failure as a short sentence naming the
// member at fault and the rule it broke, derived from the request and the
// member's modeled constraint — never as prose written at the call site. Every
// message this service produces, from a handler or from the boundary validator
// (see `crate::service::EmulatedService::override_refusal`), is built by the
// helpers below, so one rule cannot drift into a second phrasing.

/// `'{member}' {rule}` — the shape of every member-named refusal this service
/// words. The member name is single-quoted and spelled as the MODEL spells it.
pub fn member_rule(member: &str, rule: &str) -> String {
    format!("'{member}' {rule}")
}

/// A value that fails a `@pattern`, naming the modeled pattern itself.
pub fn must_match_regex(member: &str, pattern: &str) -> String {
    member_rule(member, &format!("must match regex {pattern}"))
}

/// A value below a `@range` minimum.
pub fn must_not_be_less_than(member: &str, minimum: &str) -> String {
    member_rule(member, &format!("must not be less than {minimum}"))
}

/// A value above a `@range` maximum.
pub fn must_not_be_greater_than(member: &str, maximum: &str) -> String {
    member_rule(member, &format!("must not be greater than {maximum}"))
}

/// A value shorter than a `@length` minimum. Worded as a LENGTH rather than in
/// characters or entries, because `@length` applies to both a string and a list.
pub fn must_be_at_least_long(member: &str, minimum: i64) -> String {
    member_rule(member, &format!("must have length at least {minimum}"))
}

/// A value longer than a `@length` maximum.
pub fn must_be_at_most_long(member: &str, maximum: i64) -> String {
    member_rule(member, &format!("must have length at most {maximum}"))
}

/// A value whose `@length` pins one exact size (`Position` is `len 2..2`), worded
/// by the bound it actually broke — the same wording the boundary validator gives
/// that member, so one rule reads alike wherever it is caught.
pub fn must_be_length(member: &str, length: usize, required: usize) -> String {
    if length < required {
        must_be_at_least_long(member, required as i64)
    } else {
        must_be_at_most_long(member, required as i64)
    }
}

/// A coordinate outside the range the axis it carries is documented in, named by
/// its POSITION in the list it arrived as.
///
/// Every coordinate this model carries is documented "in World Geodetic System
/// (WGS 84) format" as `[longitude, latitude]`, so each element of a coordinate
/// list has a range of its own — a longitude's meridians, a latitude's poles — and
/// it is ONE element that leaves it. The rule is therefore stated about that
/// element and the two degrees bounding it, rather than about the list: the list
/// is the right length and says where, and the caller has one number to correct.
pub fn must_be_between(member: &str, index: usize, range: &std::ops::RangeInclusive<f64>) -> String {
    member_rule(
        &format!("{member}[{index}]"),
        &format!(
            "must be between {} and {}.",
            degrees(*range.start()),
            degrees(*range.end())
        ),
    )
}

/// A degree bound as a message states it: a whole number without a fractional
/// part, because the bounds this service states are whole degrees.
fn degrees(bound: f64) -> String {
    if bound.fract() == 0.0 {
        format!("{}", bound as i64)
    } else {
        format!("{bound}")
    }
}

/// The range the element at `index` of a coordinate list has to be in: a
/// `Position` is `[longitude, latitude]` and a `BoundingBox` is two such corners
/// written as one list, so an even position carries a longitude and an odd one a
/// latitude.
pub fn axis_range(index: usize) -> &'static std::ops::RangeInclusive<f64> {
    if index.is_multiple_of(2) {
        &LONGITUDE_RANGE
    } else {
        &LATITUDE_RANGE
    }
}

/// The position of the first element of a coordinate list outside the range its
/// axis is documented in — a non-finite one included, which is in no range.
pub fn coordinate_out_of_range(values: &[f64]) -> Option<usize> {
    values
        .iter()
        .enumerate()
        .find(|(index, value)| !axis_range(*index).contains(*value))
        .map(|(index, _)| index)
}

/// An opaque identifier this service never issued, so it names nothing.
pub fn must_be_valid_id(member: &str) -> String {
    member_rule(member, "must be a valid ID.")
}

/// A cursor this service cannot resume from.
pub fn must_be_valid_token(member: &str) -> String {
    member_rule(member, "must be a valid token.")
}

/// The refusal an opaque handle this service never issued earns.
///
/// A value that breaks the contract of the MEMBER it arrived on is a field-level
/// failure, whatever the shape of the contract — a declared bound, an enumerated
/// value, or the one here, a handle whose spelling this service cannot read back —
/// so it carries [`REASON_FIELD_VALIDATION_FAILED`] and names that member.
/// [`REASON_CANNOT_PARSE`] states something else: a REQUEST the service could not
/// read at all, which names no member to point at.
pub fn invalid_id_exception(member: &str) -> ValidationException {
    validation_exception(
        REASON_FIELD_VALIDATION_FAILED,
        member,
        must_be_valid_id(member),
    )
}

/// [`invalid_id_exception`] for a cursor member: the same field-level reason, worded
/// as the token rule.
pub fn invalid_token_exception(member: &str) -> ValidationException {
    validation_exception(
        REASON_FIELD_VALIDATION_FAILED,
        member,
        must_be_valid_token(member),
    )
}

/// A `@required` member the request left out. An absent required member is
/// stated as the member BEING required rather than as a bound on a value: there
/// is no value to describe.
pub fn is_required_field(member: &str) -> String {
    member_rule(member, "is a required field")
}

/// A value outside an enumerated type's value set, naming the ENUM SHAPE the
/// member targets rather than listing its values: the shape is the contract a
/// caller looks the permitted values up in, and a long value list would make the
/// sentence grow with the model.
pub fn must_contain_enumerated_value(member: &str, enumeration: &str) -> String {
    member_rule(
        member,
        &format!("must contain an enumerated value from {enumeration}"),
    )
}

/// Members quoted the way a message naming several of them quotes each.
fn quoted(members: &[&str]) -> String {
    members
        .iter()
        .map(|member| format!("'{member}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A rule the request could have satisfied through any one of several members,
/// and satisfied through none.
pub fn at_least_one_of(members: &[&str]) -> String {
    format!(
        "At least one of the following fields must be set: {}.",
        quoted(members)
    )
}

/// Alternative members an operation does NOT require one of, more than one of
/// which the request set: setting one is permitted, setting two is not.
pub fn only_one_of(members: &[&str]) -> String {
    format!(
        "Only one of the following fields may be set: {}.",
        quoted(members)
    )
}

/// Alternative members an operation requires EXACTLY one of, which the request
/// satisfied through none of them or through more than one.
pub fn exactly_one_of(members: &[&str]) -> String {
    format!(
        "Exactly one of the following fields must be set: {}.",
        quoted(members)
    )
}

/// The members of `group` a request set, in the group's own order.
///
/// `set` carries one flag per member of `group`, in the same order. The members
/// present are what a group refusal's `FieldList` names: the entries point at the
/// fields the caller actually filled in, not at every field the rule spans.
pub fn members_present<'a>(group: &[&'a str], set: &[bool]) -> Vec<&'a str> {
    group
        .iter()
        .zip(set)
        .filter(|(_, present)| **present)
        .map(|(member, _)| *member)
        .collect()
}

/// The refusal of a group rule: the top-level message names the whole group, and
/// the `FieldList` names the members the failure implicates — the ones the request
/// SET when it set too many, and every member of the group when it set none,
/// because any one of them could have satisfied the rule.
///
/// A group rule is a field-level failure, so its reason is
/// [`REASON_FIELD_VALIDATION_FAILED`] like every other one.
pub fn group_exception(message: String, group: &[&str], present: &[&str]) -> ValidationException {
    let fields = if present.is_empty() { group } else { present };
    validation_exception_for(REASON_FIELD_VALIDATION_FAILED, fields, message)
}

/// [`group_exception`] for a group an operation does not require one of.
pub fn only_one_of_exception(group: &[&str], present: &[&str]) -> ValidationException {
    group_exception(only_one_of(group), group, present)
}

/// [`group_exception`] for a group an operation requires exactly one of.
pub fn exactly_one_of_exception(group: &[&str], present: &[&str]) -> ValidationException {
    group_exception(exactly_one_of(group), group, present)
}

/// The segment the boundary path builder writes for the step from a collection
/// into one of its children. It names no member, so it is never part of a
/// member's name nor of a field path.
const COLLECTION_STEP: &str = "member";

/// One step of a dotted boundary path, as a geo-places message names it: the
/// member, spelled as the MODEL spells it, and the ZERO-BASED position of the
/// element the path descended into, for a step into a list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PathStep {
    member: String,
    element: Option<usize>,
}

/// The steps a dotted boundary path takes, with each list position attached to
/// the member that carries it.
///
/// The boundary path builder spells a member in lowerCamel and a list element as
/// its ONE-BASED position followed by the collection step
/// (`filter.includeCountries.1.member`); a geo-places field path names the member
/// as the model spells it and the element by its zero-based position
/// (`Filter.IncludeCountries[0]`), so the position is converted here, in the one
/// place that reads it.
///
/// Capitalising each named segment recovers the model's spelling because every
/// member this service declares is PascalCase in the model and lowerCamel on the
/// wire — the regular mapping the path builder applies. A member whose model
/// spelling is not a plain capitalisation of its wire name would need the input
/// schema rather than this rule.
fn path_steps(path: &str) -> Vec<PathStep> {
    let mut steps: Vec<PathStep> = Vec::new();
    for segment in path.split('.') {
        if segment.is_empty() || segment == COLLECTION_STEP {
            continue;
        }
        // A list element's segment is its one-based position; every other
        // segment names a member. A position belongs to the member just read,
        // so it is attached to that step rather than becoming one.
        if let Some(position) = segment.parse::<usize>().ok().filter(|one_based| *one_based > 0) {
            if let Some(held) = steps.last_mut() {
                held.element = Some(position - 1);
                continue;
            }
        }
        let mut characters = segment.chars();
        let member = characters.next().map_or_else(String::new, |first| {
            first.to_ascii_uppercase().to_string() + characters.as_str()
        });
        steps.push(PathStep {
            member,
            element: None,
        });
    }
    steps
}

/// The member name a dotted request path names, spelled as the MODEL spells it.
///
/// The boundary validator reports the path in lowerCamel (`politicalView`,
/// `filter.includeCountries.1.member`), while a geo-places message names the
/// member (`PoliticalView`, `Filter.IncludeCountries`): the collection steps a
/// path takes to reach an element are not part of the member's name.
///
/// This is the member's own name, with no element position — what the model's
/// member-to-target mapping is keyed by. The name a refusal STATES is
/// [`field_path`], which points at the offending element.
pub fn member_of_path(path: &str) -> String {
    let named: Vec<String> = path_steps(path)
        .into_iter()
        .map(|step| step.member)
        .filter(|member| !member.is_empty())
        .collect();
    if named.is_empty() {
        path.to_string()
    } else {
        named.join(".")
    }
}

/// The request element a dotted boundary path points at, as a geo-places refusal
/// names it: the member path [`member_of_path`] spells, with the zero-based
/// position of the failing element appended to every member the path descended
/// INTO (`AdditionalFeatures[0]`, `Filter.IncludeCountries[3]`).
///
/// A constraint declared on a list's element shape is broken by ONE element, and
/// `ValidationExceptionField$Name` is the only machine-readable pointer back at
/// the input, so it has to name that element rather than the list: a caller
/// attributing the failure cannot otherwise tell which entry it sent was
/// rejected. A constraint declared on the collection itself (its `@length`, its
/// `@uniqueItems`) is reported at the list member, whose path carries no
/// position, and so keeps the bare member name.
pub fn field_path(path: &str) -> String {
    let named: Vec<String> = path_steps(path)
        .into_iter()
        .filter(|step| !step.member.is_empty())
        .map(|step| match step.element {
            Some(index) => format!("{}[{index}]", step.member),
            None => step.member,
        })
        .collect();
    if named.is_empty() {
        path.to_string()
    } else {
        named.join(".")
    }
}

/// This service's wording for ONE constraint the framework found violated before
/// any handler ran: the request element it names ([`field_path`], so a failing
/// list element is named by its own position), and the modeled rule it broke.
///
/// `enumeration` is the name of the enum shape the member targets, for a value
/// outside an enumerated type; the model's member-to-target mapping is not
/// carried by a runtime schema, so the caller resolves it (see
/// `crate::service::validation::enumerated_shape`) and `None` falls back to the
/// generic constraint sentence.
pub fn violation_message(
    violation: &::smithy_server_runtime::Violation,
    enumeration: Option<&str>,
) -> String {
    use ::smithy_server_runtime::ViolationKind;

    let member = field_path(&violation.path);
    match &violation.kind {
        ViolationKind::MissingRequiredMember => is_required_field(&member),
        ViolationKind::MinLength(minimum) => must_be_at_least_long(&member, *minimum),
        ViolationKind::MaxLength(maximum) => must_be_at_most_long(&member, *maximum),
        ViolationKind::MinValue(minimum) => must_not_be_less_than(&member, minimum),
        ViolationKind::MaxValue(maximum) => must_not_be_greater_than(&member, maximum),
        ViolationKind::Pattern(pattern) => must_match_regex(&member, pattern),
        ViolationKind::EnumValue(_) => match enumeration {
            Some(enumeration) => must_contain_enumerated_value(&member, enumeration),
            None => member_rule(&member, "must satisfy the constraints the model declares"),
        },
        ViolationKind::UniqueItems => member_rule(&member, "must not contain duplicate values"),
        // `ViolationKind` is `#[non_exhaustive]`: a kind this service does not
        // word yet still names its member rather than falling back to the
        // generic constraint-validator sentence.
        _ => member_rule(&member, "must satisfy the constraints the model declares"),
    }
}

/// The violations a refusal REPORTS, out of every one the constraint walk
/// recorded: the walk's own order, with the rules this service does not evaluate
/// on the value at fault left out.
///
/// A collection's `@length` bounds how many entries it may carry and its
/// `@uniqueItems` whether two of them may be equal. A collection outside its
/// length bound is refused on that bound ALONE: its size is already not one the
/// member admits, so the entries it holds are not examined for equality, and the
/// refusal states the one rule the request broke rather than a second rule about
/// a list the service never read that far. Both halves of the refusal — the
/// `FieldList` entries and the stated `Message` — are built from what this
/// returns, so they cannot disagree about which rules were broken.
///
/// Every other violation is kept, including two broken by the SAME element: an
/// element outside both a `@length` and a `@pattern` broke two rules of its own,
/// and a caller fixing its request needs each of them named.
pub fn reported_violations(
    violations: &[::smithy_server_runtime::Violation],
) -> Vec<&::smithy_server_runtime::Violation> {
    use ::smithy_server_runtime::ViolationKind;

    let outside_its_length = |path: &str| {
        violations.iter().any(|violation| {
            violation.path == path
                && matches!(
                    violation.kind,
                    ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
                )
        })
    };
    violations
        .iter()
        .filter(|violation| match violation.kind {
            ViolationKind::UniqueItems => !outside_its_length(&violation.path),
            _ => true,
        })
        .collect()
}

/// The rule a refusal's top-level `Message` STATES, out of every violation the
/// constraint walk recorded: the FIRST one.
///
/// A request can break several rules at once — two members outside their bounds, or
/// one value outside both its length bound and its pattern — and each of them is
/// reported as its own `FieldList` entry, which is the machine-readable half of the
/// refusal. The prose half states ONE of them, the rule the service refused on
/// first: it is a sentence about a rule, so a second sentence appended to it would
/// make the `Message` a list and leave it disagreeing with the entry a caller reads
/// it beside.
pub fn stated_message(
    violations: &[&::smithy_server_runtime::Violation],
    enumeration: impl Fn(&::smithy_server_runtime::Violation) -> Option<&'static str>,
) -> Option<String> {
    violations
        .first()
        .map(|violation| violation_message(violation, enumeration(violation)))
}

/// The `ValidationExceptionReason` one violation is reported under.
///
/// An absent `@required` member is the reason the model documents as "the
/// required input is missing"; every other violation is a value the service
/// read and found outside its declared rule, which is a field validation
/// failure.
pub fn violation_reason(violation: &::smithy_server_runtime::Violation) -> &'static str {
    match &violation.kind {
        ::smithy_server_runtime::ViolationKind::MissingRequiredMember => REASON_MISSING,
        _ => REASON_FIELD_VALIDATION_FAILED,
    }
}

/// A filter list the caller set and left non-empty, or `None` — an absent filter
/// list and an empty one both mean "no constraint on this dimension". Shared by
/// every operation that declares a filter.
pub fn non_empty(values: Option<&[String]>) -> Option<&[String]> {
    values.filter(|values| !values.is_empty())
}

/// Refuse a string outside the `@length` its member is modeled with, naming the
/// member and the bound it broke.
///
/// A re-check reads BOTH ends of the modeled bound, because a value below the
/// floor breaks the member's contract exactly as a value above the ceiling does:
/// honouring only one end would hold an in-process caller to half the contract the
/// boundary validator holds a client on the wire to. An absent optional member is
/// no value at all, so there is nothing to measure.
pub fn check_modeled_length(
    value: Option<&str>,
    member: &str,
    length: std::ops::RangeInclusive<usize>,
) -> Result<(), ValidationException> {
    let Some(value) = value else {
        return Ok(());
    };
    let characters = value.chars().count();
    let broken = if characters < *length.start() {
        Some(must_be_at_least_long(member, *length.start() as i64))
    } else if characters > *length.end() {
        Some(must_be_at_most_long(member, *length.end() as i64))
    } else {
        None
    };
    match broken {
        Some(message) => Err(validation_exception(
            REASON_FIELD_VALIDATION_FAILED,
            member,
            message,
        )),
        None => Ok(()),
    }
}

/// The inclusive minimum number of characters a free-form query may carry.
///
/// Every free-form query member the model declares carries the SAME `@length`
/// (`AutocompleteRequest$QueryText`, `SuggestRequest$QueryText`,
/// `GeocodeRequest$QueryText` and `SearchTextRequest$QueryText` are each `len
/// 1..200`), so an empty query is a value no such member admits: the service reads
/// it and refuses it rather than matching it against nothing.
///
/// SOURCE: `smithy_query(query="operation",operation="Autocomplete")` and its
/// siblings.
pub const QUERY_TEXT_MIN: usize = 1;

/// The inclusive maximum number of characters a free-form query may carry, the
/// ceiling of that same modeled `@length`.
///
/// A free-form query longer than that is refused rather than matched. That also
/// BOUNDS the matching work one request can ask for — the tokens a query produces,
/// and so the runs each candidate's text is located in, cannot grow past this
/// ceiling.
pub const QUERY_TEXT_MAX: usize = 200;

/// Refuse a free-form query outside the modeled query length
/// ([`QUERY_TEXT_MIN`]..=[`QUERY_TEXT_MAX`]), naming the member it was supplied
/// under.
pub fn check_query_text(
    query_text: Option<&str>,
    member: &str,
) -> Result<(), ValidationException> {
    check_modeled_length(query_text, member, QUERY_TEXT_MIN..=QUERY_TEXT_MAX)
}

/// Refuse a `Language` outside the modeled `LanguageTag` length (`len 2..35`).
pub fn check_language(language: Option<&str>) -> Result<(), ValidationException> {
    /// `LanguageTag` is modeled `len 2..35`.
    const LANGUAGE_TAG_LENGTH: std::ops::RangeInclusive<usize> = 2..=35;

    check_modeled_length(language, "Language", LANGUAGE_TAG_LENGTH)
}

/// The modeled `CountryCode` pattern a `PoliticalView` must satisfy, as the model
/// writes it (`CountryCode`, `@pattern`).
pub const COUNTRY_CODE_PATTERN: &str = "^([A-Z]{2}|[A-Z]{3})$";

/// Does `code` satisfy the modeled `CountryCode` pattern
/// [`COUNTRY_CODE_PATTERN`] — the alpha-2 or alpha-3 form every country code the
/// model carries is held to, whether it arrives as a `PoliticalView` or as an
/// entry of a `CountryCodeList`? The ONE reading of that pattern, so a code
/// accepted on one member cannot be refused on another.
pub fn is_country_code(code: &str) -> bool {
    matches!(code.len(), 2 | 3) && code.chars().all(|character| character.is_ascii_uppercase())
}

/// Refuse a `PoliticalView` that does not satisfy the modeled `CountryCode`
/// pattern [`COUNTRY_CODE_PATTERN`].
pub fn check_political_view(political_view: Option<&str>) -> Result<(), ValidationException> {
    let Some(requested) = political_view else {
        return Ok(());
    };
    if is_country_code(requested) {
        Ok(())
    } else {
        Err(validation_exception(
            REASON_FIELD_VALIDATION_FAILED,
            "PoliticalView",
            must_match_regex("PoliticalView", COUNTRY_CODE_PATTERN),
        ))
    }
}

/// The ISO 3166-1 officially assigned country codes, as `(alpha-2, alpha-3)`
/// pairs — the register the modeled `CountryCode` ("the alpha-2 or alpha-3
/// character code for the political view of a country") draws from, and the only
/// mapping that can report a caller's alpha-2 view as the alpha-3 `CountryCode3`
/// the result items model.
///
/// SOURCE: ISO 3166-1, the officially assigned entries (249 of them); the
/// user-assigned and reserved ranges are deliberately absent, because no country
/// is assigned to them and so no alpha-3 form of one exists to report. Written out
/// here rather than taken from a crate so this service adds no entry to the
/// workspace's dependency lock, which the serialized landing step cannot merge
/// while other fixes land in parallel.
const ISO_3166_1_COUNTRIES: [(&str, &str); 249] = [
    ("AD", "AND"), ("AE", "ARE"), ("AF", "AFG"), ("AG", "ATG"), ("AI", "AIA"),
    ("AL", "ALB"), ("AM", "ARM"), ("AO", "AGO"), ("AQ", "ATA"), ("AR", "ARG"),
    ("AS", "ASM"), ("AT", "AUT"), ("AU", "AUS"), ("AW", "ABW"), ("AX", "ALA"),
    ("AZ", "AZE"), ("BA", "BIH"), ("BB", "BRB"), ("BD", "BGD"), ("BE", "BEL"),
    ("BF", "BFA"), ("BG", "BGR"), ("BH", "BHR"), ("BI", "BDI"), ("BJ", "BEN"),
    ("BL", "BLM"), ("BM", "BMU"), ("BN", "BRN"), ("BO", "BOL"), ("BQ", "BES"),
    ("BR", "BRA"), ("BS", "BHS"), ("BT", "BTN"), ("BV", "BVT"), ("BW", "BWA"),
    ("BY", "BLR"), ("BZ", "BLZ"), ("CA", "CAN"), ("CC", "CCK"), ("CD", "COD"),
    ("CF", "CAF"), ("CG", "COG"), ("CH", "CHE"), ("CI", "CIV"), ("CK", "COK"),
    ("CL", "CHL"), ("CM", "CMR"), ("CN", "CHN"), ("CO", "COL"), ("CR", "CRI"),
    ("CU", "CUB"), ("CV", "CPV"), ("CW", "CUW"), ("CX", "CXR"), ("CY", "CYP"),
    ("CZ", "CZE"), ("DE", "DEU"), ("DJ", "DJI"), ("DK", "DNK"), ("DM", "DMA"),
    ("DO", "DOM"), ("DZ", "DZA"), ("EC", "ECU"), ("EE", "EST"), ("EG", "EGY"),
    ("EH", "ESH"), ("ER", "ERI"), ("ES", "ESP"), ("ET", "ETH"), ("FI", "FIN"),
    ("FJ", "FJI"), ("FK", "FLK"), ("FM", "FSM"), ("FO", "FRO"), ("FR", "FRA"),
    ("GA", "GAB"), ("GB", "GBR"), ("GD", "GRD"), ("GE", "GEO"), ("GF", "GUF"),
    ("GG", "GGY"), ("GH", "GHA"), ("GI", "GIB"), ("GL", "GRL"), ("GM", "GMB"),
    ("GN", "GIN"), ("GP", "GLP"), ("GQ", "GNQ"), ("GR", "GRC"), ("GS", "SGS"),
    ("GT", "GTM"), ("GU", "GUM"), ("GW", "GNB"), ("GY", "GUY"), ("HK", "HKG"),
    ("HM", "HMD"), ("HN", "HND"), ("HR", "HRV"), ("HT", "HTI"), ("HU", "HUN"),
    ("ID", "IDN"), ("IE", "IRL"), ("IL", "ISR"), ("IM", "IMN"), ("IN", "IND"),
    ("IO", "IOT"), ("IQ", "IRQ"), ("IR", "IRN"), ("IS", "ISL"), ("IT", "ITA"),
    ("JE", "JEY"), ("JM", "JAM"), ("JO", "JOR"), ("JP", "JPN"), ("KE", "KEN"),
    ("KG", "KGZ"), ("KH", "KHM"), ("KI", "KIR"), ("KM", "COM"), ("KN", "KNA"),
    ("KP", "PRK"), ("KR", "KOR"), ("KW", "KWT"), ("KY", "CYM"), ("KZ", "KAZ"),
    ("LA", "LAO"), ("LB", "LBN"), ("LC", "LCA"), ("LI", "LIE"), ("LK", "LKA"),
    ("LR", "LBR"), ("LS", "LSO"), ("LT", "LTU"), ("LU", "LUX"), ("LV", "LVA"),
    ("LY", "LBY"), ("MA", "MAR"), ("MC", "MCO"), ("MD", "MDA"), ("ME", "MNE"),
    ("MF", "MAF"), ("MG", "MDG"), ("MH", "MHL"), ("MK", "MKD"), ("ML", "MLI"),
    ("MM", "MMR"), ("MN", "MNG"), ("MO", "MAC"), ("MP", "MNP"), ("MQ", "MTQ"),
    ("MR", "MRT"), ("MS", "MSR"), ("MT", "MLT"), ("MU", "MUS"), ("MV", "MDV"),
    ("MW", "MWI"), ("MX", "MEX"), ("MY", "MYS"), ("MZ", "MOZ"), ("NA", "NAM"),
    ("NC", "NCL"), ("NE", "NER"), ("NF", "NFK"), ("NG", "NGA"), ("NI", "NIC"),
    ("NL", "NLD"), ("NO", "NOR"), ("NP", "NPL"), ("NR", "NRU"), ("NU", "NIU"),
    ("NZ", "NZL"), ("OM", "OMN"), ("PA", "PAN"), ("PE", "PER"), ("PF", "PYF"),
    ("PG", "PNG"), ("PH", "PHL"), ("PK", "PAK"), ("PL", "POL"), ("PM", "SPM"),
    ("PN", "PCN"), ("PR", "PRI"), ("PS", "PSE"), ("PT", "PRT"), ("PW", "PLW"),
    ("PY", "PRY"), ("QA", "QAT"), ("RE", "REU"), ("RO", "ROU"), ("RS", "SRB"),
    ("RU", "RUS"), ("RW", "RWA"), ("SA", "SAU"), ("SB", "SLB"), ("SC", "SYC"),
    ("SD", "SDN"), ("SE", "SWE"), ("SG", "SGP"), ("SH", "SHN"), ("SI", "SVN"),
    ("SJ", "SJM"), ("SK", "SVK"), ("SL", "SLE"), ("SM", "SMR"), ("SN", "SEN"),
    ("SO", "SOM"), ("SR", "SUR"), ("SS", "SSD"), ("ST", "STP"), ("SV", "SLV"),
    ("SX", "SXM"), ("SY", "SYR"), ("SZ", "SWZ"), ("TC", "TCA"), ("TD", "TCD"),
    ("TF", "ATF"), ("TG", "TGO"), ("TH", "THA"), ("TJ", "TJK"), ("TK", "TKL"),
    ("TL", "TLS"), ("TM", "TKM"), ("TN", "TUN"), ("TO", "TON"), ("TR", "TUR"),
    ("TT", "TTO"), ("TV", "TUV"), ("TW", "TWN"), ("TZ", "TZA"), ("UA", "UKR"),
    ("UG", "UGA"), ("UM", "UMI"), ("US", "USA"), ("UY", "URY"), ("UZ", "UZB"),
    ("VA", "VAT"), ("VC", "VCT"), ("VE", "VEN"), ("VG", "VGB"), ("VI", "VIR"),
    ("VN", "VNM"), ("VU", "VUT"), ("WF", "WLF"), ("WS", "WSM"), ("YE", "YEM"),
    ("YT", "MYT"), ("ZA", "ZAF"), ("ZM", "ZMB"), ("ZW", "ZWE"),
];

/// The alpha-3 code of the country an alpha-2 or alpha-3 `CountryCode` names, or
/// `None` when [`ISO_3166_1_COUNTRIES`] assigns no country to it.
pub fn country_alpha3(code: &str) -> Option<&'static str> {
    ISO_3166_1_COUNTRIES
        .iter()
        .find(|(alpha2, alpha3)| *alpha2 == code || *alpha3 == code)
        .map(|(_, alpha3)| *alpha3)
}

/// The `PoliticalView` to report, in the alpha-3 form the result items model
/// (`CountryCode3`, `pattern ^[A-Z]{3}$`), for the alpha-2 or alpha-3 code the
/// caller asked with; `Ok(None)` when the caller asked for no political view.
///
/// A political view names a COUNTRY — "the alpha-2 or alpha-3 character code for
/// the political view of a country" (`CountryCode`) — so the view is resolved
/// against ISO 3166-1, the register that code set comes from, and NOT against the
/// places this service happens to hold: a view is a point of view on the whole
/// result set, not a place in it. A code that satisfies the modeled pattern but
/// names no country (the ISO user-assigned range, say) cannot be reported in
/// alpha-3 form at all, so it is refused; the code is `@sensitive`, so the
/// refusal names the member, not the value.
pub fn resolve_political_view(
    requested: Option<&str>,
) -> Result<Option<String>, ValidationException> {
    let Some(requested) = requested else {
        return Ok(None);
    };
    check_political_view(Some(requested))?;
    country_alpha3(requested)
        .map(|alpha3| Some(alpha3.to_string()))
        .ok_or_else(|| {
            validation_exception(
                REASON_FIELD_VALIDATION_FAILED,
                "PoliticalView",
                member_rule(
                    "PoliticalView",
                    "must be an ISO 3166-1 alpha-2 or alpha-3 country code.",
                ),
            )
        })
}

// ---------------------------------------------------------------------------
// Pagination
// ---------------------------------------------------------------------------

/// Field separator inside a decoded `NextToken`. A unit separator cannot appear in
/// an operation name, a fingerprint or a decimal offset, so the fields always split
/// cleanly.
const TOKEN_SEPARATOR: char = '\u{1f}';

/// One value written so that NO other value renders as the same text: the bytes
/// it spends, then the value itself.
///
/// A canonical rendering that joins values with a separator is only one-to-one
/// while no value can carry that separator, and the text a query dimension
/// carries is free-form — a free-form query is any text, a filter entry is any
/// 1..100 characters with no modeled `pattern` — so values do carry it. Writing
/// each value length-first keeps every boundary recoverable from the text, so
/// two renderings are equal only when the values behind them are: the same
/// length-prefixed shape a `QueryId` writes its blocks in
/// ([`encode_query_id`]).
fn length_delimited(value: &str) -> String {
    format!("{}:{value}", value.len())
}

/// The entries of one LIST dimension, canonicalized for [`query_fingerprint`]:
/// each entry [length-delimited](length_delimited), in the order the request
/// named them.
///
/// Joining the entries alone would render two different lists alike whenever an
/// entry carries the separator — a two-entry list and the one entry that spells
/// both are then one text — which is exactly the collapse the length makes
/// impossible.
pub fn fingerprint_list(values: &[String]) -> String {
    values
        .iter()
        .map(|value| length_delimited(value.as_str()))
        .collect::<Vec<_>>()
        .join(",")
}

/// The coordinates of one dimension, canonicalized for [`query_fingerprint`] the
/// same way a list's entries are, so every dimension of a query renders under one
/// rule.
pub fn fingerprint_coordinates(values: &[f64]) -> String {
    fingerprint_list(&values.iter().map(f64::to_string).collect::<Vec<_>>())
}

/// A short, stable fingerprint of the query a page was produced under.
///
/// A `NextToken` is only meaningful for the query that produced it: replaying it
/// against a different query would resume in a sequence its offset does not belong
/// to. The fingerprint travels inside the token so such a replay is refused instead
/// of being answered from the wrong sequence.
///
/// That holds only while DISTINCT queries fingerprint distinctly, so each
/// dimension's value is written [length-first](length_delimited) rather than
/// pasted between separators the value itself may carry; a list dimension's own
/// entries are written the same way ([`fingerprint_list`]).
///
/// A query's DIMENSIONS are every part of the request that decides which records
/// the operation selects, or the order it selects them in — the term and the kind
/// of term, the search area, the filters, and the political view, which decides
/// which country each record is in and so which of them a country filter admits
/// ([`PlaceRecord::in_countries`]). What only decides how a selected record is
/// RENDERED (the result language, the additional features asked for) is no
/// dimension: it leaves the sequence an offset indexes into untouched.
pub fn query_fingerprint(dimensions: &[(&str, String)]) -> String {
    let canonical = dimensions
        .iter()
        .map(|(dimension, value)| format!("{dimension}={}", length_delimited(value)))
        .collect::<Vec<_>>()
        .join(";");
    hex::encode(Sha256::digest(canonical.as_bytes()))[..16].to_string()
}

/// Encode an opaque `NextToken` for an operation, a query and the offset the next
/// page starts at.
pub fn encode_page_token(operation: &str, fingerprint: &str, offset: usize) -> String {
    hex::encode(format!(
        "{operation}{TOKEN_SEPARATOR}{fingerprint}{TOKEN_SEPARATOR}{offset}"
    ))
}

/// Read back the payload an opaque token carries, admitting ONLY the spelling
/// this service mints.
///
/// An opaque token stands for exactly the string a response handed out, so a
/// token is this service's only when it is character-for-character one it issued.
/// Hex is a case-insensitive encoding — the same bytes have an upper-case and a
/// mixed-case spelling beside the lower-case one `hex::encode` emits — so the
/// payload is read back only when it re-encodes to the very string the caller
/// sent; every other spelling of it is a token no response ever carried.
pub fn decode_opaque(token: &str) -> Option<String> {
    let payload = hex::decode(token).ok()?;
    if hex::encode(&payload) != token {
        return None;
    }
    String::from_utf8(payload).ok()
}

/// `bytes` as one unpadded base64url token: the spelling every opaque token this
/// service hands out whose payload is BYTES rather than text is rendered in — a
/// place handle ([`place_id_from_seed`]) and the `QueryId` of a query suggestion
/// ([`encode_query_id`]).
///
/// base64url is URL- and path-safe, which a handle has to be — a `PlaceId` travels
/// in `GET /v2/place/{PlaceId}` — and it spends four characters on every three
/// bytes where hex spends six, which is what keeps a token carrying a whole
/// retained query inside the length its member is modeled with.
///
/// The encoding is the runtime's own base64 encoder; base64url (RFC 4648 section
/// 5, "base64url") is that same encoding over an alphabet whose last two
/// characters are `-` and `_` instead of `+` and `/`, written without the `=`
/// padding, which is the whole of the adjustment made here.
pub fn opaque_token(bytes: &[u8]) -> String {
    ::aws_smithy_types::base64::encode(bytes)
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

/// Read back the bytes an [`opaque_token`] carries, admitting ONLY the spelling
/// this service mints.
///
/// As with [`decode_opaque`], a token stands for exactly the string a response
/// handed out, and the same bytes have other base64 spellings beside the one the
/// minter emits — the padded form, the `+`/`/` alphabet, a trailing group whose
/// unused bits are not zero, a letter in the other case. The bytes are read back
/// only when they re-encode to the very string the caller sent; every other
/// spelling of them is a token no response of this service ever carried.
pub fn decode_opaque_bytes(token: &str) -> Option<Vec<u8>> {
    // The runtime's decoder reads the padded, `+`/`/` form, so the token is
    // written back into it before decoding; a length that no unpadded token can
    // have leaves the padding malformed and the decode fails.
    let mut padded = token.replace('-', "+").replace('_', "/");
    padded.push_str(&"=".repeat((4 - token.len() % 4) % 4));
    let bytes = ::aws_smithy_types::base64::decode(padded).ok()?;
    (opaque_token(&bytes) == token).then_some(bytes)
}

/// Decode a `NextToken` back to the offset it resumes at, refusing one this
/// operation and query did not issue.
pub fn decode_page_token(token: &str, operation: &str, fingerprint: &str) -> Option<usize> {
    let decoded = decode_opaque(token)?;
    let mut fields = decoded.split(TOKEN_SEPARATOR);
    let (Some(token_operation), Some(token_fingerprint), Some(offset), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return None;
    };
    if token_operation != operation || token_fingerprint != fingerprint {
        return None;
    }
    offset.parse().ok()
}

/// Where a paginated request resumes: the offset the `NextToken` it carries names,
/// or the start of the sequence when it carries none.
///
/// This is the service's ONE statement of how a cursor is read back — which member
/// is read, that an absent member means the first page, which dimensions of the
/// query take part in deciding whether the cursor belongs to this request
/// ([`decode_page_token`]), and the reason, field and wording a cursor this service
/// cannot resume earns ([`must_be_valid_token`]). Every paginated operation reads
/// its cursor through here, so a change to how a page is resumed, or to how a bad
/// cursor is refused, is made once for the whole service rather than per operation.
///
/// The refusal is handed back as the modeled `ValidationException` itself, which
/// each operation lifts into its own error enum: the enum is the only part of the
/// rule an operation still spells out.
pub fn resume_offset(
    token: Option<&str>,
    operation: &str,
    fingerprint: &str,
) -> Result<usize, ValidationException> {
    match token {
        None => Ok(0),
        Some(token) => decode_page_token(token, operation, fingerprint)
            .ok_or_else(|| invalid_token_exception("NextToken")),
    }
}

/// One page of candidates, and the token that resumes after it.
#[derive(Debug)]
pub struct Page {
    pub items: Vec<Scored>,
    /// Set only when candidates remain after this page.
    pub next_token: Option<String>,
}

/// Take the page starting at `offset` out of an ordered candidate list.
pub fn take_page(
    operation: &str,
    fingerprint: &str,
    ordered: &[Scored],
    offset: usize,
    page_size: usize,
) -> Page {
    let page_size = page_size.max(1);
    let items: Vec<Scored> = ordered.iter().skip(offset).take(page_size).copied().collect();
    let next_offset = offset.saturating_add(items.len());
    let next_token = (next_offset < ordered.len())
        .then(|| encode_page_token(operation, fingerprint, next_offset));
    Page { items, next_token }
}

// ---------------------------------------------------------------------------
// The state
// ---------------------------------------------------------------------------

/// What a `PlaceId` names: the catalog record the handle belongs to, and the
/// political view it identifies that record UNDER.
///
/// A record has one handle per attribution it carries — its default one and one
/// for each political view that reattributes it — so resolving a handle answers
/// both questions at once: which place, and under which view's attribution.
#[derive(Debug, Clone)]
pub struct PlaceHandle {
    /// Index into [`ComAmazonawsGeoplacesPlacesserviceState::places`].
    pub index: usize,
    /// The political view the handle names the place under, as an alpha-3 country
    /// code; `None` for the place's default attribution.
    pub political_view: Option<String>,
}

/// Per-service state for com-amazonaws-geoplaces-placesservice. A handler reaches it through [`service_state`].
#[derive(Debug)]
pub struct ComAmazonawsGeoplacesPlacesserviceState {
    /// The seeded catalog: the single source of truth for every operation.
    pub places: Vec<PlaceRecord>,
    /// Every handle the catalog hands out — each record's own and each of its
    /// political-view attributions' — to the place and view it names, for
    /// GetPlace's lookup.
    pub place_index: BTreeMap<String, PlaceHandle>,
    /// The `PricingBucket` each operation reports, keyed by operation name and —
    /// for the storage-priced variant — `"<operation>/<IntendedUse>"`. The KEYS
    /// carry the request values that select a tier; the VALUES are pricing TIERS
    /// ([`PRICING_BUCKET_CORE`], [`PRICING_BUCKET_LABEL`],
    /// [`PRICING_BUCKET_STORED`]), which are spelled in the pricing vocabulary and
    /// never in the request's, seeded from [`PRICED_OPERATIONS`].
    pub pricing_buckets: BTreeMap<String, String>,
}

impl Default for ComAmazonawsGeoplacesPlacesserviceState {
    fn default() -> Self {
        seed_catalog()
    }
}

impl ComAmazonawsGeoplacesPlacesserviceState {
    /// The record a `PlaceId` names, or `None` when the catalog holds no such place.
    pub fn place(&self, place_id: &str) -> Option<&PlaceRecord> {
        self.resolve_place(place_id).map(|(place, _)| place)
    }

    /// The record a `PlaceId` names and the political view the handle names it
    /// UNDER, or `None` when the catalog holds no such place.
    ///
    /// A handle issued for a view-attributed result resolves back to that view's
    /// attribution, so a client that persists the handle it got re-reads the place
    /// as it was reported to it.
    ///
    /// The lookup is EXACT, as it is for every other opaque token this service
    /// mints ([`decode_opaque`]): a handle is this service's only when it is
    /// character-for-character one a response handed out, so no re-spelling of one
    /// — padded, re-cased or otherwise normalized — resolves to a place.
    pub fn resolve_place(&self, place_id: &str) -> Option<(&PlaceRecord, Option<&str>)> {
        let handle = self.place_index.get(place_id)?;
        let place = self.places.get(handle.index)?;
        Some((place, handle.political_view.as_deref()))
    }

    /// The `PricingBucket` for one call: the tier THIS request is charged in.
    ///
    /// The bucket is a pricing TIER, not the operation that served the request,
    /// and the tier follows WHAT the request asked for before it follows which
    /// operation answered it:
    ///
    /// * a request that declares `IntendedUse: Storage` falls in the storage tier
    ///   ([`PRICING_BUCKET_STORED`]), because the model documents such requests as
    ///   "charged at a higher rate"; the tier is reported under its own pricing
    ///   token, never under the request value that selected it, and an operation
    ///   whose own `IntendedUse` enum declares no stored value has no such tier to
    ///   report ([`PRICED_OPERATIONS`]);
    /// * a request that asks for `AdditionalFeatures` beyond the core result is
    ///   answered with data beside the core fields, so it falls in the feature
    ///   tier ([`PRICING_BUCKET_ADVANCED`]) whichever operation served it;
    /// * a request that names the core-fields value of `AdditionalFeatures` and
    ///   nothing else asked to be charged for the core fields, so it falls in the
    ///   core tier ([`PRICING_BUCKET_CORE`]) whichever operation served it;
    /// * every other request falls in the tier its operation's core query is
    ///   charged in, as [`PRICED_OPERATIONS`] records it: operations priced alike
    ///   share a tier token, so the header a client reads differs between
    ///   operations exactly where their pricing does.
    pub fn pricing_bucket(
        &self,
        operation: &str,
        intended_use: Option<&str>,
        features: RequestedFeatures<'_>,
    ) -> String {
        let storage = intended_use.is_some_and(|value| value == INTENDED_USE_STORAGE);
        if storage {
            if let Some(bucket) = self
                .pricing_buckets
                .get(&format!("{operation}/{INTENDED_USE_STORAGE}"))
            {
                return bucket.clone();
            }
        }
        if features.beyond_core() {
            return PRICING_BUCKET_ADVANCED.to_string();
        }
        if features.named_core_only() {
            return PRICING_BUCKET_CORE.to_string();
        }
        self.pricing_buckets
            .get(operation)
            .cloned()
            .unwrap_or_else(|| PRICING_BUCKET_CORE.to_string())
    }

    /// Every record a free-form query matches, in no particular order.
    pub fn text_candidates(&self, query: &str) -> Vec<Scored> {
        self.candidates(query, PlaceRecord::text_score)
    }

    /// Every record a partially typed query completes to, in no particular order.
    pub fn completion_candidates(&self, query: &str) -> Vec<Scored> {
        self.candidates(query, PlaceRecord::completion_score)
    }

    /// Every record the query one [`SuggestedQuery`] names selects, in no
    /// particular order: the places the KIND of term the query was minted for
    /// searches for.
    ///
    /// "The query type. Category queries will search for places which have an
    /// entry matching the given category, for example "doctor office".
    /// BusinessChain queries will search for instances of a given business"
    /// (`SuggestQueryResult$QueryType`): a suggested query is a query of its
    /// declared kind, so it selects the places that CARRY the term — the category
    /// the term names, or the business the term names — and not the places whose
    /// indexed text happens to spell the term's words. It is the same membership
    /// every other operation of this service tests
    /// ([`PlaceRecord::has_category_term`], [`PlaceRecord::has_business_chain`]),
    /// the one a request names by `IncludeCategories`, `IncludeFoodTypes` or
    /// `IncludeBusinessChains`.
    ///
    /// Membership either holds or it does not, so every selected record answers
    /// the query in full and they are ranked by what [`order_by_relevance`] ranks
    /// equally matching records by: how much of the term the record's own name
    /// named, then proximity.
    ///
    /// [`order_by_relevance`]: ComAmazonawsGeoplacesPlacesserviceState::order_by_relevance
    pub fn suggested_candidates(&self, query: &SuggestedQuery) -> Vec<Scored> {
        let term = std::slice::from_ref(&query.term);
        // The kind decides the membership ONCE, for the whole catalog walk: a kind
        // `decode_query_id` admits no id for selects no place at all.
        let carries: fn(&PlaceRecord, &[String]) -> bool = match query.query_type.as_str() {
            QUERY_TYPE_CATEGORY => PlaceRecord::has_category_term,
            QUERY_TYPE_BUSINESS_CHAIN => PlaceRecord::has_business_chain,
            _ => return Vec::new(),
        };
        let tokens = normalize_tokens(&query.term);
        self.places
            .iter()
            .enumerate()
            .filter(|(_, place)| carries(place, term))
            .map(|(index, place)| Scored {
                index,
                score: 1.0,
                name_score: place.name_score(&tokens),
                named_share: place.names_named_share(&tokens),
                distance: 0,
            })
            .collect()
    }

    /// Every record one free-form query scores against, under the scoring the
    /// calling operation uses.
    fn candidates(
        &self,
        query: &str,
        score: impl Fn(&PlaceRecord, &[String]) -> Option<f64>,
    ) -> Vec<Scored> {
        let tokens = normalize_tokens(query);
        self.places
            .iter()
            .enumerate()
            .filter_map(|(index, place)| {
                score(place, &tokens).map(|score| Scored {
                    index,
                    score,
                    name_score: place.name_score(&tokens),
                    named_share: place.names_named_share(&tokens),
                    distance: 0,
                })
            })
            .collect()
    }

    /// Every record a structured query matches, in no particular order, matched
    /// under the political view the request's results are served in
    /// ([`PlaceRecord::component_score`]).
    pub fn component_candidates(
        &self,
        components: &[(&str, String)],
        political_view: Option<&str>,
    ) -> Vec<Scored> {
        self.places
            .iter()
            .enumerate()
            .filter_map(|(index, place)| {
                place
                    .component_score(components, political_view)
                    .map(|score| Scored {
                        index,
                        score,
                        name_score: 0.0,
                        named_share: 0.0,
                        distance: 0,
                    })
            })
            .collect()
    }

    /// Keep the candidates a STRUCTURED query answers with: the ones at the finest
    /// granularity the place data holds for the levels that query named
    /// ([`COMPONENT_GRANULARITY`]).
    ///
    /// A `QueryComponents` member names an address LEVEL, so a query made only of
    /// components resolves at the granularity of the finest member it supplied —
    /// "country X, region Y, locality Z" asks for that locality and not for the
    /// streets inside it. Where the place data holds no place at that level for
    /// the query, the match DEGRADES to the finest coarser level the query named
    /// that it does hold: a house number the data has no numbered address for
    /// narrows the answer to the street the query named, rather than voiding it.
    /// A query no level it named is held for resolves to nothing, there being no
    /// place in the data at any level it asked about.
    pub fn retain_query_granularity(
        &self,
        candidates: &mut Vec<Scored>,
        components: &[(&'static str, String)],
    ) {
        if granularity_place_types(components).is_none() {
            return;
        }
        let at_level = |place_types: &'static [&'static str]| {
            move |candidate: &Scored| {
                place_types.contains(&self.places[candidate.index].place_type.as_str())
            }
        };
        for (component, place_types) in COMPONENT_GRANULARITY.iter().rev() {
            if !components.iter().any(|(supplied, _)| supplied == component) {
                continue;
            }
            if candidates.iter().any(at_level(place_types)) {
                candidates.retain(at_level(place_types));
                return;
            }
        }
        // No level this query named holds a place for it.
        candidates.clear();
    }

    /// Every record within `radius` metres of `position`, nearest first; with no
    /// radius, every record, nearest first.
    pub fn nearby(&self, position: [f64; 2], radius: Option<i64>) -> Vec<Scored> {
        let mut candidates: Vec<Scored> = self
            .places
            .iter()
            .enumerate()
            .map(|(index, place)| Scored {
                index,
                score: 1.0,
                name_score: 0.0,
                named_share: 0.0,
                distance: distance_metres(position, place.position),
            })
            .filter(|candidate| radius.is_none_or(|radius| candidate.distance <= radius))
            .collect();
        self.order_by_distance(&mut candidates);
        candidates
    }

    /// The records a `position` RESOLVES to: the places that stand at it or beside
    /// it, nearest first and, among those equally near, FINEST FIRST.
    ///
    /// Resolving a position is positional by definition, so a candidate has to be
    /// AT the position rather than merely be the closest record the catalog
    /// happens to hold: a place is at `position` when the point falls inside the
    /// place's own extent (its `MapView`, which scales with the place's
    /// granularity — a country covers a region of the world, a point of interest
    /// covers its own block) or inside the neighbourhood the service frames the
    /// place's point with ([`PlaceRecord::covers`]), which is what puts a position
    /// BESIDE a crossing or an address standing a street away. A position no place
    /// stands at resolves to NO records, which is an empty `ResultItems` list
    /// rather than an address somewhere else.
    ///
    /// A point inside a country is also inside the region, sub-region and locality
    /// of that country that contain it, so the candidates are ranked by
    /// [`granularity_rank`] — the most specific place containing the point first.
    /// That is what makes ReverseGeocode's documented default of one result
    /// ("Default value: 1") the finest answer the catalog can give rather than an
    /// arbitrary one of the levels covering the point: "reverse geocode converts
    /// geographic coordinates into a human-readable address or place", and the
    /// address of a point is the finest one that contains it.
    ///
    /// One answer per POINT ADDRESS: a coordinate has a single street address, so
    /// of the numbered addresses around it only the nearest answers
    /// ([`is_numbered_address`]) — the others address their own points, not this
    /// one.
    ///
    /// An explicit radius is the caller's own bound — "the maximum distance in
    /// meters from the QueryPosition from which a result will be returned"
    /// (`ReverseGeocodeRequest$QueryRadius`) — and it bounds the distance the
    /// result REPORTS, which is the only distance the caller can see. It therefore
    /// WIDENS the extent test rather than replacing it: every place covering the
    /// position is zero metres away and so inside any radius, and a place that
    /// does not cover it joins them when its own distance is within the bound.
    ///
    /// Either way the `Distance` a candidate carries is the one every result of
    /// this service reports ([`PlaceRecord::reported_distance_from`]): zero where
    /// the position is inside the record's own extent, and the metres between them
    /// where it is not — so a `Distance` of zero and a result whose extent encloses
    /// the queried position mean each other, and a place reported from beside the
    /// position carries the distance a caller measures to it.
    pub fn at_position(&self, position: [f64; 2], radius: Option<i64>) -> Vec<Scored> {
        // What each record would REPORT, computed BEFORE any bound is applied:
        // zero where the position is inside the record's own extent, the metres
        // between them otherwise. The caller's radius then bounds that reported
        // distance — the same number the response carries — so a record is kept
        // exactly when the `Distance` it would come back with is within the
        // radius; with no radius a record is kept when the position stands at it.
        // Beside it travel how FINE the record is and the distance to its own
        // position, which order the records that all contain the point and so all
        // report zero.
        let mut reported: Vec<(Scored, usize, i64)> = self
            .places
            .iter()
            .enumerate()
            .filter_map(|(index, place)| {
                let own = distance_metres(position, place.position);
                let reported = place.reported_distance_from(position);
                let selected = match radius {
                    Some(radius) => reported <= radius,
                    None => place.covers(position),
                };
                selected.then(|| {
                    (
                        Scored {
                            index,
                            score: 1.0,
                            name_score: 0.0,
                            named_share: 0.0,
                            distance: reported,
                        },
                        granularity_rank(&place.place_type),
                        own,
                    )
                })
            })
            .collect();
        reported.sort_by(
            |(left, left_rank, left_own), (right, right_rank, right_own)| {
                left.distance
                    .cmp(&right.distance)
                    .then(right_rank.cmp(left_rank))
                    .then(left_own.cmp(right_own))
                    .then_with(|| self.tie_break(left, right))
            },
        );
        let mut candidates: Vec<Scored> = reported
            .into_iter()
            .map(|(candidate, _, _)| candidate)
            .collect();
        // "Reverse geocode converts geographic coordinates into a human-readable
        // address or place": a coordinate HAS one street address — the nearest
        // numbered address at it ([`NUMBERED_ADDRESS_PLACE_TYPES`]). Every other
        // numbered address around it is the address of a DIFFERENT point, however
        // near it stands, so it is not a second answer for this one. A place that
        // is no point's address — the crossings bounding the block, the business
        // standing at it, the areas containing it — describes this position in its
        // own right, so every one of them answers.
        let mut addressed = false;
        candidates.retain(|candidate| {
            if !is_numbered_address(&self.places[candidate.index].place_type) {
                return true;
            }
            !std::mem::replace(&mut addressed, true)
        });
        candidates
    }

    /// Order candidates nearest first, breaking ties by title and then by `PlaceId`
    /// so the sequence a `NextToken` resumes in is total and stable.
    pub fn order_by_distance(&self, candidates: &mut [Scored]) {
        candidates.sort_by(|left, right| {
            left.distance
                .cmp(&right.distance)
                .then_with(|| self.tie_break(left, right))
        });
    }

    /// Order candidates by relevance: the share of the query each one answered
    /// first, then the AREA the query named ahead of the results standing inside
    /// it, then nearest first, then the one the query NAMED ahead of the one that
    /// merely sits in an area the query named, then by title and `PlaceId`.
    ///
    /// A free-form query names a PLACE. When one of the results is a place whose
    /// own name the query accounted for completely
    /// ([`Scored::names_the_whole_name`]) and whose extent encloses the other
    /// results it matched, that place is what the caller asked for and the rest
    /// merely stand inside it: a query naming a city answers with the city, then
    /// with the places in it, rather than with the nearest business whose own name
    /// the query named a fragment of. A result that encloses none of the others —
    /// a business, an address, an area somewhere else that shares the name — is
    /// not promoted, so the ranking is unchanged for every query that names no
    /// such area.
    ///
    /// Below that line proximity decides, which is what a reference position is
    /// for, and the share of the query a result's own names accounted for decides
    /// between results that are also equally near (every result of a request with
    /// no reference position is at the modeled default distance of 0, so there
    /// that share decides).
    pub fn order_by_relevance(&self, candidates: &mut [Scored]) {
        // Which candidates ENCLOSE another matched place, counted only for the
        // candidates the query named in full — the places that can be the area the
        // query asked for. The walk is bounded by the candidates, which the catalog
        // bounds.
        let encloses: Vec<bool> = candidates
            .iter()
            .map(|candidate| {
                if !candidate.names_the_whole_name() {
                    return false;
                }
                let place = &self.places[candidate.index];
                candidates.iter().any(|other| {
                    other.index != candidate.index
                        && place.covers(self.places[other.index].position)
                })
            })
            .collect();
        let mut ranked: Vec<(bool, Scored)> =
            encloses.into_iter().zip(candidates.iter().copied()).collect();
        ranked.sort_by(|(left_encloses, left), (right_encloses, right)| {
            right
                .score
                .total_cmp(&left.score)
                .then(right_encloses.cmp(left_encloses))
                .then(left.distance.cmp(&right.distance))
                .then(right.name_score.total_cmp(&left.name_score))
                .then_with(|| self.tie_break(left, right))
        });
        for (slot, (_, ranked)) in candidates.iter_mut().zip(ranked) {
            *slot = ranked;
        }
    }

    fn tie_break(&self, left: &Scored, right: &Scored) -> std::cmp::Ordering {
        let left = &self.places[left.index];
        let right = &self.places[right.index];
        right
            .places_covered
            .cmp(&left.places_covered)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.place_id.cmp(&right.place_id))
    }

    /// Apply the [area](SearchArea) a request named to the candidates it matched:
    /// keep the places inside the bounding box it named, keep the places within
    /// the circle it named, and measure each remaining candidate's `Distance`
    /// from the reference position it named — or refuse the request when a
    /// coordinate member it named carries no coordinate ([`check_bounding_box`],
    /// [`check_position`]) or the circle it named carries a radius outside the
    /// metres that member models ([`CIRCLE_RADIUS`]).
    ///
    /// The area members are modeled the same way wherever they appear, so every
    /// operation that declares them applies them through here: the field path a
    /// refusal names, the containment test, and the reference point `Distance` is
    /// measured from are decided once for the whole service.
    ///
    /// `Distance` is measured from the reference POSITION the request named,
    /// whichever of the alternative area members named it: the position the caller
    /// biased towards, or the centre of the circle the results must lie within. An
    /// area that names no position — a bounding box, which is an area with no
    /// distinguished point, or no area at all — leaves a candidate the distance it
    /// already carries (the modeled default of 0, or the distance from a
    /// `QueryPosition` the operation searched around).
    pub fn apply_search_area(
        &self,
        candidates: &mut Vec<Scored>,
        area: SearchArea<'_>,
    ) -> Result<(), ValidationException> {
        if let Some(values) = area.bounding_box {
            // A box's corners are coordinates, held to the contract every other
            // coordinate member is held to.
            let box_ = check_bounding_box(BOUNDING_BOX_MEMBER, values)?;
            candidates.retain(|candidate| self.places[candidate.index].within_bounding_box(box_));
        }
        if let Some(circle) = area.circle {
            // A circle's `Center` is "the center position in World Geodetic System
            // (WGS 84) format": it both bounds the area (a place farther from it
            // than the radius is outside) and IS the centre of the search area, so
            // the one distance measured here is both the containment test and the
            // candidate's reported `Distance`.
            let center = check_position(CIRCLE_CENTER_MEMBER, &circle.center)?;
            // A circle's `Radius` is a bounded numeric member like any other, so
            // it is re-checked here beside the centre: a radius outside the
            // metres the member models names no area to search in, and is
            // refused rather than answered with whatever the containment test
            // happens to keep.
            CIRCLE_RADIUS.check(Some(circle.radius))?;
            // The centre is a reference position the request named, and the metres
            // the radius test measures from it are that candidate's `Distance`: the
            // two ways of naming the same point report the same distance.
            candidates.retain_mut(|candidate| {
                let metres = distance_metres(center, self.places[candidate.index].position);
                candidate.distance = metres;
                metres <= circle.radius
            });
        }
        if let Some(bias) = area.bias_position {
            for candidate in &mut *candidates {
                candidate.distance = distance_metres(bias, self.places[candidate.index].position);
            }
        }
        Ok(())
    }

    /// The records matched by BOTH a free-form and a structured query, scored as the
    /// mean of the two scores: a request that carries `QueryText` and
    /// `QueryComponents` is asking for places that satisfy both.
    pub fn intersect(left: &[Scored], right: &[Scored]) -> Vec<Scored> {
        left.iter()
            .filter_map(|candidate| {
                right
                    .iter()
                    .find(|other| other.index == candidate.index)
                    .map(|other| Scored {
                        index: candidate.index,
                        score: (candidate.score + other.score) / 2.0,
                        name_score: candidate.name_score.max(other.name_score),
                        named_share: candidate.named_share.max(other.named_share),
                        distance: candidate.distance,
                    })
            })
            .collect()
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsGeoplacesPlacesserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsGeoplacesPlacesserviceState>)
}

// ---------------------------------------------------------------------------
// The seeded catalog
// ---------------------------------------------------------------------------

/// The tier each operation's `PricingBucket` reports for a query that asks for
/// nothing in particular, and whether that operation models a STORED use at all:
/// every one of the service's modeled operations declares the member as
/// `@required`, and recorded behavior prices the operations that complete what a
/// user is typing — the completion operation and the suggestion operation —
/// together in [`PRICING_BUCKET_LABEL`], apart from the catalog searches'
/// [`PRICING_BUCKET_CORE`].
///
/// The third column says whether this operation's own `*IntendedUse` enum declares
/// the stored value beside `SingleUse`: the type-ahead operations model
/// `SingleUse` alone, so no request of theirs can ask for the stored tier and the
/// storage-priced row is not seeded for them.
const PRICED_OPERATIONS: [(&str, &str, bool); 7] = [
    ("Autocomplete", PRICING_BUCKET_LABEL, false),
    ("Geocode", PRICING_BUCKET_CORE, true),
    ("GetPlace", PRICING_BUCKET_CORE, true),
    ("ReverseGeocode", PRICING_BUCKET_CORE, true),
    ("SearchNearby", PRICING_BUCKET_CORE, true),
    ("SearchText", PRICING_BUCKET_CORE, true),
    ("Suggest", PRICING_BUCKET_LABEL, false),
];

/// A time zone as `(name, seconds from UTC)`: the zone's name and how far it sits
/// from UTC, signed the way a civil offset is written — negative west of
/// Greenwich. The modeled `TimeZone` members are projected from the pair
/// ([`utc_offset_modeled`]).
const EASTERN: (&str, i64) = ("America/New_York", -18_000);
/// See [`EASTERN`].
const CENTRAL: (&str, i64) = ("America/Chicago", -21_600);
/// See [`EASTERN`].
const MOUNTAIN: (&str, i64) = ("America/Denver", -25_200);
/// See [`EASTERN`].
const PACIFIC: (&str, i64) = ("America/Los_Angeles", -28_800);
/// See [`EASTERN`].
const CENTRAL_EUROPEAN: (&str, i64) = ("Europe/Paris", 3_600);
/// See [`EASTERN`].
const EASTERN_EUROPEAN: (&str, i64) = ("Europe/Kyiv", 7_200);

/// A US administrative area, down to the locality: the country is the same for
/// every US record, so only the levels below it are named here.
///
/// `sub_region` is the county as `(bare name, division word)`: the name alone is
/// what `Address$SubRegion$Name` reports, and the division word reaches a response
/// only through the `Title`/`Label` of the place that IS that county. US counties
/// are named by [`county`]; an area that is a county-equivalent under another word
/// (a parish, a borough, a federal district) names its own, or none.
fn us_area(
    region_code: &str,
    region_name: &str,
    sub_region: (&str, &str),
    locality: &str,
    postal_code: &str,
) -> AddressRecord {
    AddressRecord {
        country_code2: "US".to_string(),
        country_code3: "USA".to_string(),
        country_name: "United States".to_string(),
        region_code: region_code.to_string(),
        region_name: region_name.to_string(),
        sub_region_name: sub_region.0.to_string(),
        sub_region_division: sub_region.1.to_string(),
        locality: locality.to_string(),
        district: None,
        // A locality's own postal code is the central one of the settlement; a
        // street address inside it carries the code of that street
        // (see [`street_in`]).
        postal_code: postal_code.to_string(),
        street: None,
        address_number: None,
        intersection: Vec::new(),
        secondary_address_components: Vec::new(),
        language: "en".to_string(),
        names_by_language: BTreeMap::new(),
    }
}

/// A US county, as [`us_area`] takes a sub-region: the bare name the `SubRegion`
/// component reports, and the division word its display name carries.
fn county(name: &str) -> (&str, &str) {
    (name, "County")
}

/// An administrative area that is its own sub-region under no division word — a
/// federal district, or a city that IS the county-equivalent.
fn bare_sub_region(name: &str) -> (&str, &str) {
    (name, "")
}

/// The name text this entry holds in other languages, as
/// [`AddressRecord::names_by_language`] keys it: `(BCP 47 tag, names)` pairs.
fn names_in(variants: &[(&str, AddressNames)]) -> BTreeMap<String, AddressNames> {
    variants
        .iter()
        .map(|(tag, names)| ((*tag).to_string(), names.clone()))
        .collect()
}

/// A street address inside an administrative `area`: the same administrative
/// levels, plus the street line, the district it sits in and the postal code of
/// that street. An empty `number` is a street with no address number on it.
fn street_in(
    area: &AddressRecord,
    number: &str,
    street: &str,
    postal_code: &str,
    district: Option<&str>,
) -> AddressRecord {
    AddressRecord {
        address_number: (!number.is_empty()).then(|| number.to_string()),
        street: Some(street.to_string()),
        postal_code: postal_code.to_string(),
        district: district.map(str::to_string),
        ..area.clone()
    }
}

/// The crossing of `streets` inside an administrative `area`: the same
/// administrative levels and the postal code of the crossing, with the crossing
/// streets in place of a street line of its own ([`AddressRecord::intersection`]).
fn crossing_in(
    area: &AddressRecord,
    streets: &[&str],
    postal_code: &str,
    district: Option<&str>,
) -> AddressRecord {
    AddressRecord {
        address_number: None,
        street: None,
        intersection: streets.iter().map(|street| (*street).to_string()).collect(),
        postal_code: postal_code.to_string(),
        district: district.map(str::to_string),
        ..area.clone()
    }
}

#[cfg(test)]
mod tests;
