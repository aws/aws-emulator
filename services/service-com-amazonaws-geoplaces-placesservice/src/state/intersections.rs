// SPDX-License-Identifier: CC0-1.0

//! Intersections: the street crossings near one result's address.
//!
//! "All Intersections that are near the provided address"
//! (`GeocodeResultItem$Intersections`), each an `Intersection` — a place of its
//! own, with its own handle, title, address and position — rather than a property
//! of the result that names it. A crossing is therefore a CATALOG RECORD like any
//! other place ([`PLACE_TYPE_INTERSECTION`]), whose address names the streets that
//! cross there ("name of the streets in the intersection",
//! `Address$Intersection`) in place of a street and a number.
//!
//! Which crossings are near an address is read off the addresses themselves, the
//! way the secondary-address relation is ([`RelatedPlaces`]): a crossing is near an
//! address when the two sit in the same settlement and the crossing names a street
//! the address itself lies on — the street it is numbered along, or, for a result
//! that is a crossing, the streets crossing at it. They are reported NEAREST
//! FIRST, by the metres between the crossing and the routing position of the
//! address that names it.
//!
//! The feature `Intersections` ([`FEATURE_INTERSECTIONS`]) is what asks for them,
//! so a request that does not name that value resolves nothing and reports
//! nothing, and an operation whose own `*AdditionalFeature` enum does not declare
//! the value can never ask.
//!
//! As with the related places, the crossings are RESOLVED against the catalog and
//! RENDERED afterwards, so a handler that composes its response off the catalog
//! lock ([`copied_out`](crate::state::copied_out)) can read them while it holds the
//! guard and project them once it has let go.

use super::*;
use crate::ops::types::Intersection;

/// How the streets of a crossing are written on one line: "Pennsylvania Ave NW &
/// 17th St NW" names the two streets that cross there, in the order the address
/// holds them.
const CROSSING_SEPARATOR: &str = " & ";

impl AddressRecord {
    /// `Address.Intersection` — "name of the streets in the intersection" — or
    /// `None` for an address that is not at a crossing: a street address carries
    /// the member not as an empty list but not at all.
    pub fn intersection_modeled(&self) -> Option<Vec<String>> {
        if self.intersection.is_empty() {
            return None;
        }
        Some(self.intersection.clone())
    }

    /// The crossing as an address line writes it, or `None` for an address that
    /// is not at one.
    pub fn intersection_line(&self) -> Option<String> {
        if self.intersection.is_empty() {
            return None;
        }
        Some(self.intersection.join(CROSSING_SEPARATOR))
    }

    /// The streets this address lies ON: the one it is numbered along, or the
    /// ones that cross where it is.
    pub fn streets(&self) -> Vec<&str> {
        match self.street.as_deref().filter(|street| !street.is_empty()) {
            Some(street) => vec![street],
            None => self
                .intersection
                .iter()
                .map(String::as_str)
                .filter(|street| !street.is_empty())
                .collect(),
        }
    }

    /// Does `street` cross here — is it one of the streets this crossing names?
    pub fn crosses(&self, street: &str) -> bool {
        let wanted = normalize_tokens(street);
        !wanted.is_empty()
            && self
                .intersection
                .iter()
                .any(|crossing| normalize_tokens(crossing) == wanted)
    }

    /// Do these two addresses name the same SETTLEMENT — the same locality of the
    /// same administrative area of the same country?
    ///
    /// Street names repeat across settlements, so this is what keeps a crossing
    /// near the address on its own street rather than near every address on a
    /// street of that name anywhere.
    pub fn in_same_settlement(&self, other: &Self) -> bool {
        self.country_code3 == other.country_code3
            && self.region_code == other.region_code
            && self.sub_region_name == other.sub_region_name
            && self.locality == other.locality
    }
}

impl PlaceRecord {
    /// Is this place a street crossing — a place of type Intersection, whose
    /// address names the streets that cross at it?
    pub fn is_intersection(&self) -> bool {
        self.place_type == PLACE_TYPE_INTERSECTION
    }

    /// The position a route to this place is measured from: its access point —
    /// "position of the access point" is where a traveller reaches the place —
    /// and the place's own position where the record holds none.
    ///
    /// It is what `Intersection$RouteDistance` ("the distance from the routing
    /// position of the nearby address to the street result") is measured from.
    pub fn routing_position(&self) -> [f64; 2] {
        self.access_points
            .first()
            .copied()
            .unwrap_or(self.position)
    }
}

impl ComAmazonawsGeoplacesPlacesserviceState {
    /// The crossings near `place`, NEAREST FIRST: the catalog's intersection
    /// records that sit in the same settlement as this place and name a street
    /// this place's own address lies on, the place itself excluded.
    ///
    /// The addresses are compared AS THE POLITICAL VIEW attributes them, the same
    /// attribution the result reporting them is composed from.
    pub fn intersections_of(
        &self,
        place: &PlaceRecord,
        political_view: Option<&str>,
    ) -> Vec<&PlaceRecord> {
        self.crossing_indices_of(place, political_view)
            .into_iter()
            .map(|index| &self.places[index])
            .collect()
    }

    /// The crossings near a result, read out of the catalog for a request that
    /// ASKED for them.
    ///
    /// A request that did not name [`FEATURE_INTERSECTIONS`] is reported no
    /// crossings, so none is resolved either and no request pays for a catalog
    /// walk whose answer it cannot be shown.
    pub fn intersections_near(
        &self,
        place: &PlaceRecord,
        features: RequestedFeatures<'_>,
        political_view: Option<&str>,
    ) -> NearbyIntersections {
        if !features.wants(FEATURE_INTERSECTIONS) {
            return NearbyIntersections::default();
        }
        NearbyIntersections {
            routed_from: place.routing_position(),
            crossings: self
                .intersections_of(place, political_view)
                .into_iter()
                .cloned()
                .collect(),
        }
    }
}

/// The crossings near ONE result, as the records the catalog holds for them,
/// nearest first, beside the routing position they were measured from.
///
/// The records are copied out of the catalog so the crossings can be resolved
/// under the catalog lock and rendered after it is released.
#[derive(Debug, Clone, Default)]
pub struct NearbyIntersections {
    /// The result's own routing position ([`PlaceRecord::routing_position`]),
    /// which `RouteDistance` is measured from.
    routed_from: [f64; 2],
    crossings: Vec<PlaceRecord>,
}

impl NearbyIntersections {
    /// `Intersections`: "all Intersections that are near the provided address",
    /// rendered exactly as the result they hang off is. The modeled list is
    /// `len 1..`, so a result the catalog holds no crossing near reports no list
    /// at all.
    ///
    /// `reference` is the position the request measured its results from — the
    /// position it queried or biased towards — which `Distance` ("the distance in
    /// meters from the QueryPosition") is measured from; a request that named no
    /// such position has no reference point, so that member is left unreported
    /// while `RouteDistance`, measured inside the response's own data, is not.
    pub fn intersections(
        &self,
        rendering: PlaceRendering<'_>,
        reference: Option<[f64; 2]>,
    ) -> Option<Vec<Intersection>> {
        if self.crossings.is_empty() {
            return None;
        }
        Some(
            self.crossings
                .iter()
                .map(|crossing| Intersection {
                    place_id: crossing.place_id_in(rendering.political_view).to_string(),
                    title: crossing.title_modeled_in(rendering.political_view, rendering.language),
                    address: Some(crossing.address_modeled_in(
                        rendering.political_view,
                        rendering.language,
                        rendering.naming,
                    )),
                    position: Some(crossing.position_modeled()),
                    distance: reference.map(|from| distance_metres(from, crossing.position)),
                    route_distance: Some(distance_metres(self.routed_from, crossing.position)),
                    map_view: Some(crossing.map_view_modeled()),
                    // The crossing's access points stay behind the feature that
                    // gates every other reported access point ([`FEATURE_ACCESS`]),
                    // so a request reports them for the places it names or for
                    // none of them.
                    access_points: rendering.features.access_points(crossing),
                })
                .collect(),
        )
    }
}
