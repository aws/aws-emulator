// SPDX-License-Identifier: CC0-1.0

//! Proximity: what a position RESOLVES to, and what stands NEAR what it resolves
//! to.
//!
//! A reverse geocode "converts geographic coordinates into a human-readable
//! address or place" and is answered with "nearby results" for the queried
//! position — `ReverseGeocodeRequest$QueryPosition` documents that "results closer
//! to the position will be ranked higher then results further away from the
//! position", so a reported result is not only a place the position stands INSIDE:
//! a place standing beside the position is a result too, reported at the metres
//! between them.
//!
//! Two questions, answered here for the whole service:
//!
//! * How far away is a result? `Distance` is "the distance in meters from the
//!   QueryPosition", and a place's own extent is "the bounding box enclosing the
//!   geometric shape (area or line) that an individual result covers" — so a
//!   position INSIDE that extent is nought metres from the result, and a position
//!   outside it is its real distance away, whether or not the result was still
//!   near enough to report ([`PlaceRecord::reported_distance_from`]).
//! * Which places stand near the ones a position resolved to? The street crossings
//!   on their own streets ([`ComAmazonawsGeoplacesPlacesserviceState::crossing_indices_of`]),
//!   which are places of type `Intersection` in their own right — the crossings
//!   that bound the block an address sits on — reported as results of their own
//!   beside the address they are near.

use std::collections::BTreeSet;

use super::*;

impl PlaceRecord {
    /// Is `position` inside this place's OWN extent: the box enclosing "the
    /// geometric shape (area or line) that an individual result covers"?
    ///
    /// An area encloses the points inside it; a place whose geometry is a line or
    /// a point encloses the run of the street or the point itself, at the
    /// precision the record holds it.
    pub fn extent_contains(&self, position: [f64; 2]) -> bool {
        box_contains(self.map_view, position)
    }

    /// The `Distance` this place REPORTS for `position`: "the distance in meters
    /// from the QueryPosition".
    ///
    /// Nought where the position is inside the place's own extent — the point is
    /// on the area, the street or the point the result covers, so there are no
    /// metres between them — and the great-circle distance to the place's own
    /// position otherwise. A `Distance` of nought and a result whose extent
    /// encloses the queried position therefore mean each other, whichever way the
    /// result was selected.
    pub fn reported_distance_from(&self, position: [f64; 2]) -> i64 {
        if self.extent_contains(position) {
            0
        } else {
            distance_metres(position, self.position)
        }
    }
}

impl ComAmazonawsGeoplacesPlacesserviceState {
    /// The catalog positions of the crossings near `place`, NEAREST FIRST: the
    /// intersection records that sit in the same settlement as this place and name
    /// a street its own address lies on, the place itself excluded.
    ///
    /// The same walk [`Self::intersections_of`] reports as a result's
    /// `Intersections`, by catalog index, so a crossing can also be reported as a
    /// RESULT of its own rather than only as a member of the result it is near.
    pub fn crossing_indices_of(
        &self,
        place: &PlaceRecord,
        political_view: Option<&str>,
    ) -> Vec<usize> {
        let address = place.address_in(political_view);
        let streets = address.streets();
        if streets.is_empty() {
            return Vec::new();
        }
        let mut crossings: Vec<usize> = self
            .places
            .iter()
            .enumerate()
            .filter(|(_, candidate)| {
                if !candidate.is_intersection() || candidate.place_id == place.place_id {
                    return false;
                }
                let crossing = candidate.address_in(political_view);
                crossing.in_same_settlement(address)
                    && streets.iter().any(|street| crossing.crosses(street))
            })
            .map(|(index, _)| index)
            .collect();
        let routed_from = place.routing_position();
        crossings.sort_by_key(|crossing| distance_metres(routed_from, self.places[*crossing].position));
        crossings
    }

    /// The crossings that stand near the places a position RESOLVED to, as
    /// candidates of their own: nearest first, none of them a place `reported`
    /// already carries, and none further from the position than a `QueryRadius`
    /// the caller bounded the answer by.
    ///
    /// A crossing on the street a resolved place lies on is a place AT that
    /// position in its own right — the crossings bounding the block an address
    /// sits on are what a caller reverse-geocoding a point on that block is
    /// answered with beside the address — so each is a result, carrying its own
    /// `PlaceId`, `PlaceType`, `Title`, `Address`, `Position`, `Distance` and
    /// `MapView`, and not merely a member of the result it is near.
    pub fn crossings_near(
        &self,
        near: &[Scored],
        reported: &[Scored],
        position: [f64; 2],
        radius: Option<i64>,
        political_view: Option<&str>,
    ) -> Vec<Scored> {
        let mut seen: BTreeSet<usize> = reported.iter().map(|scored| scored.index).collect();
        let mut crossings: Vec<Scored> = Vec::new();
        for near in near {
            for index in self.crossing_indices_of(&self.places[near.index], political_view) {
                if !seen.insert(index) {
                    continue;
                }
                let distance = self.places[index].reported_distance_from(position);
                if radius.is_some_and(|radius| distance > radius) {
                    continue;
                }
                crossings.push(Scored {
                    index,
                    score: 1.0,
                    name_score: 0.0,
                    named_share: 0.0,
                    distance,
                });
            }
        }
        self.order_by_distance(&mut crossings);
        crossings
    }
}
