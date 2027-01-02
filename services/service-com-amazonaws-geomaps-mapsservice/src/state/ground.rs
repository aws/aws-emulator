// SPDX-License-Identifier: CC0-1.0

//! The ground this service's rasters depict: what covers it, and how it looks
//! at the resolution an image is drawn at.
//!
//! [`super::assets::elevation_at`] is the world's RELIEF — one smooth closed
//! form, so every asset that samples the same ground reports the same height.
//! Relief alone is not what an image of the ground shows: a picture of a city
//! block is not flat because the land there is flat, it is a picture of what
//! COVERS the land — water, ice, the arid surface, vegetation, the built-up
//! surface — and of the texture that cover has. This module is that second half
//! of the world:
//!
//! * [`cover_at`] classifies the ground into the land-cover surfaces the
//!   published style catalog paints ([`super::Palette::land_cover`], keyed by
//!   the id of the style layer that draws each one), so a vector render paints
//!   a cover in the colour the style publishes for it.
//! * [`texture_at`] is the cover's own texture, summed over the scales an image
//!   of the given ground resolution can show: an image never carries detail
//!   finer than its pixels, so the octaves below the pixel are left out rather
//!   than aliased into it.
//!
//! Both are pure functions of position, so two rasters over the same ground
//! agree: the imagery tile `GetTile` serves for a piece of ground and the
//! static map `GetStaticMap` renders over it paint the same cover.

use super::assets::{elevation_at, terrain_color};
use super::canvas::RasterEncoding;
use super::{ColorStops, Hsla, Palette, Rgba};

/// What a rendered map paints its ground from.
///
/// A style that reads a photographic raster tileset of its own is a PICTURE of
/// the ground; one drawn from vector sources is a DRAWING of it. The two are
/// different renders and therefore different documents, which is why the
/// encoding follows from this and not from the request: a photograph is served
/// in the photographic encoding, a drawing in the lossless one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundPaint {
    /// Photography of the ground, as an imagery-backed style renders it.
    Imagery,
    /// The ground drawn from the style's published vector surfaces.
    Basemap,
}

impl GroundPaint {
    /// The encoding a render painted this way produces.
    pub const fn encoding(self) -> RasterEncoding {
        match self {
            Self::Imagery => RasterEncoding::Jpeg,
            Self::Basemap => RasterEncoding::Png,
        }
    }
}

/// How the ground at one position is covered.
///
/// The variants are the land-cover surfaces the published style documents state
/// a fill for, plus open water, which is published as its own surface
/// (`water_fill`) rather than as land cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GroundCover {
    Water,
    Glacier,
    Beach,
    Greenspace,
    Desert,
    Urban,
}

impl GroundCover {
    /// Every cover the ground can carry, in catalog order.
    pub const ALL: [Self; 6] = [
        Self::Water,
        Self::Glacier,
        Self::Beach,
        Self::Greenspace,
        Self::Desert,
        Self::Urban,
    ];

    /// The id of the published style layer that draws this cover, or `None` for
    /// open water, which the catalog publishes outside the land-cover family.
    pub fn layer(self) -> Option<&'static str> {
        match self {
            Self::Water => None,
            Self::Glacier => Some(super::GLACIER_LAYER),
            Self::Beach => Some(super::BEACH_LAYER),
            Self::Greenspace => Some(super::GREENSPACE_LAYER),
            Self::Desert => Some(super::DESERT_LAYER),
            Self::Urban => Some(super::URBAN_LAYER),
        }
    }
}

/// The ground at one position: what covers it and how high it stands.
///
/// The two are read together because the cover follows from the relief: one
/// sample of the field answers both, so a raster that paints a pixel does not
/// evaluate the world twice for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundSample {
    pub cover: GroundCover,
    /// Elevation in metres, from [`elevation_at`].
    pub elevation: f64,
}

/// The ground at a position.
///
/// Water and ice are decided by the relief the world already has — water is
/// ground below sea level, permanent ice is ground high enough or far enough
/// from the equator to keep it — and the shore is the strip of land barely
/// above the water. The rest of the land is classified by how arid and how
/// settled it is, each a field in its own right, so the covers form the patches
/// of a landscape rather than a grid.
pub fn sample_at(lon: f64, lat: f64) -> GroundSample {
    let elevation = elevation_at(lon, lat);
    let cover = if elevation < 0.0 {
        GroundCover::Water
    } else if elevation >= PERMANENT_ICE_ELEVATION_M || lat.abs() >= POLAR_CIRCLE_DEGREES {
        GroundCover::Glacier
    } else if elevation < SHORE_ELEVATION_M {
        GroundCover::Beach
    } else if patchwork(lon, lat, DRYNESS_SALT) >= ARID_SHARE {
        GroundCover::Desert
    } else if patchwork(lon, lat, SETTLEMENT_SALT) >= SETTLED_SHARE {
        GroundCover::Urban
    } else {
        GroundCover::Greenspace
    };
    GroundSample { cover, elevation }
}

/// The cover the ground carries at a position.
pub fn cover_at(lon: f64, lat: f64) -> GroundCover {
    sample_at(lon, lat).cover
}

/// The ground's texture at a position, in `-1.0..=1.0`, as far as an image
/// whose pixels each cover `degrees_per_pixel` of ground can show it.
///
/// Summed from the texture's octaves down to the finest one a pixel of that
/// size resolves: a feature half a pixel across cannot be drawn, so it is left
/// out rather than aliased in. That is also what makes the same ground look the
/// same in two images of the same resolution, and a closer image carry more
/// detail than a wider one.
pub fn texture_at(lon: f64, lat: f64, degrees_per_pixel: f64) -> f64 {
    // The finest octave worth summing is the one whose cell spans about two
    // pixels, which is the finest detail a pixel grid can carry at all.
    let finest = cells_within((2.0 * degrees_per_pixel).max(0.0));
    let mut total = 0.0;
    let mut weight = 0.0;
    let mut amplitude = 1.0;
    let mut cells = finest;
    for _ in 0..TEXTURE_OCTAVES {
        total += amplitude * (2.0 * value_noise(lon, lat, cells, TEXTURE_SALT) - 1.0);
        weight += amplitude;
        amplitude *= TEXTURE_PERSISTENCE;
        if cells <= COARSEST_TEXTURE_CELLS {
            break;
        }
        cells /= 2;
    }
    if weight <= 0.0 {
        return 0.0;
    }
    (total / weight).clamp(-1.0, 1.0)
}

/// What PHOTOGRAPHY of the ground at a position shows, for an image whose
/// pixels cover `degrees_per_pixel` of ground and that is drawn at `zoom`.
///
/// The cover's published surface, shaded by the texture that cover has: imagery
/// of bare rock, of a forest and of a built-up surface differ pixel by pixel,
/// and that variation is what a photographic raster carries.
pub fn imagery_rgba(
    palette: &Palette,
    lon: f64,
    lat: f64,
    zoom: f64,
    degrees_per_pixel: f64,
) -> Rgba {
    let base = cover_rgba(palette, sample_at(lon, lat), zoom);
    let relief = texture_at(lon, lat, degrees_per_pixel);
    shade(base, 1.0 + relief * TEXTURE_CONTRAST)
}

/// What a VECTOR render of the ground at a position paints, at `zoom`.
///
/// The cover's published surface, flat: a style document paints a land-cover
/// surface one colour per class at a zoom, so a vector render carries the
/// cover's edges rather than its texture.
pub fn basemap_rgba(palette: &Palette, lon: f64, lat: f64, zoom: f64) -> Rgba {
    cover_rgba(palette, sample_at(lon, lat), zoom)
}

/// The colour the palette paints one ground sample in at `zoom`.
///
/// A cover the style publishes no surface for is painted as the ground it sits
/// on: the bare relief every raster of this service shades the same way
/// ([`terrain_color`]), so a style that states no ramp for a cover still
/// renders the terrain under it.
fn cover_rgba(palette: &Palette, sample: GroundSample, zoom: f64) -> Rgba {
    if sample.cover == GroundCover::Water {
        return palette.water.rgba();
    }
    match sample
        .cover
        .layer()
        .and_then(|layer| palette.land_cover_fill(layer))
    {
        Some(stops) => stops_at(stops, zoom).rgba(),
        None => terrain_color(palette, sample.elevation),
    }
}

/// The colour a published ramp states at `zoom`: the interpolation between the
/// stops it is stated at, held at the first and the last stop outside them —
/// the same reading a MapLibre `interpolate` expression has.
fn stops_at(stops: ColorStops, zoom: f64) -> Hsla {
    let Some((first_zoom, first)) = stops.first().copied() else {
        return Hsla::new(0, 0, 0);
    };
    if zoom <= first_zoom {
        return first;
    }
    for pair in stops.windows(2) {
        let [(low_zoom, low), (high_zoom, high)] = [pair[0], pair[1]];
        if zoom >= high_zoom {
            continue;
        }
        let span = high_zoom - low_zoom;
        if span <= 0.0 {
            return high;
        }
        let factor = (zoom - low_zoom) / span;
        return mix_hsla(low, high, factor);
    }
    stops
        .last()
        .map_or(first, |(_, color)| *color)
}

/// One colour `factor` of the way to another, interpolated in the notation the
/// published styles state them in.
fn mix_hsla(from: Hsla, to: Hsla, factor: f64) -> Hsla {
    let factor = factor.clamp(0.0, 1.0);
    let mix = |a: f64, b: f64| a + (b - a) * factor;
    Hsla {
        hue: mix(f64::from(from.hue), f64::from(to.hue)).round() as u16,
        saturation: mix(f64::from(from.saturation), f64::from(to.saturation)).round() as u8,
        lightness: mix(f64::from(from.lightness), f64::from(to.lightness)).round() as u8,
        alpha: mix(f64::from(from.alpha), f64::from(to.alpha)).round() as u16,
    }
}

/// One colour with every channel scaled by `factor`, clamped to the channel
/// range: how a texture lightens or darkens the surface it covers.
fn shade(color: Rgba, factor: f64) -> Rgba {
    let channel = |value: u8| (f64::from(value) * factor).round().clamp(0.0, 255.0) as u8;
    [
        channel(color[0]),
        channel(color[1]),
        channel(color[2]),
        color[3],
    ]
}

/// A landscape field in `0.0..=1.0`: smooth value noise summed over the scales
/// a landscape varies at, from regions down to parcels.
fn patchwork(lon: f64, lat: f64, salt: u64) -> f64 {
    let mut total = 0.0;
    let mut weight = 0.0;
    let mut amplitude = 1.0;
    let mut cells = COARSEST_COVER_CELLS;
    for _ in 0..COVER_OCTAVES {
        total += amplitude * value_noise(lon, lat, cells, salt);
        weight += amplitude;
        amplitude *= COVER_PERSISTENCE;
        cells = cells.saturating_mul(COVER_LACUNARITY);
    }
    if weight <= 0.0 {
        return 0.0;
    }
    (total / weight).clamp(0.0, 1.0)
}

/// Smooth value noise in `0.0..=1.0` on a lattice of `cells` cells around the
/// world.
///
/// `cells` is a power of two, so the lattice closes after a whole turn of
/// longitude by masking the index rather than dividing by it: the field is
/// continuous across the antimeridian, and the interpolation between lattice
/// values has zero slope at a cell edge, so it is continuous everywhere.
fn value_noise(lon: f64, lat: f64, cells: u32, salt: u64) -> f64 {
    let scale = f64::from(cells.max(1)) / 360.0;
    let x = (lon + 180.0) * scale;
    let y = (lat + 90.0) * scale;
    if !x.is_finite() || !y.is_finite() {
        return 0.0;
    }
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = smoothstep(x - x0);
    let fy = smoothstep(y - y0);
    let ix = x0 as i64;
    let iy = y0 as i64;
    let mask = u64::from(cells.max(1) - 1);
    let corner = |dx: i64, dy: i64| lattice_value(ix + dx, iy + dy, mask, salt);
    let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * fx;
    let bottom = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * fx;
    top + (bottom - top) * fy
}

/// The value one lattice node carries, in `0.0..=1.0`: a hash of its
/// coordinates, with the longitude index wrapped onto the turn, so the field is
/// a pure function of position and needs nothing stored.
fn lattice_value(ix: i64, iy: i64, mask: u64, salt: u64) -> f64 {
    let x = (ix as u64) & mask;
    let y = iy as u64;
    let mut state = salt ^ x.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    state ^= y.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    // SplitMix64's finalizer: the avalanche that turns a lattice index into a
    // value with no structure of its own left in it.
    state = (state ^ (state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    state = (state ^ (state >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    state ^= state >> 31;
    (state >> 11) as f64 / (1_u64 << 53) as f64
}

/// The smoothstep `t*t*(3-2t)`: zero slope at both ends, so value noise has no
/// seam at a cell edge.
fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The finest texture octave — a power of two of cells around the world — whose
/// cell is still at least `degrees` of longitude across.
fn cells_within(degrees: f64) -> u32 {
    let mut cells = COARSEST_TEXTURE_CELLS;
    while cells < FINEST_TEXTURE_CELLS && 360.0 / f64::from(cells * 2) >= degrees {
        cells *= 2;
    }
    cells
}

/// Ground at or above this elevation keeps permanent ice.
const PERMANENT_ICE_ELEVATION_M: f64 = 1_500.0;

/// The latitude the polar circles sit at, beyond which the ground keeps ice the
/// year round.
const POLAR_CIRCLE_DEGREES: f64 = 66.5;

/// Land below this elevation is the shore: the strip between the water and the
/// land cover behind it.
const SHORE_ELEVATION_M: f64 = 40.0;

/// How much of the land is arid, and how much of the rest is built up: the
/// share of the dryness and settlement fields above which the ground carries
/// that cover.
const ARID_SHARE: f64 = 0.62;
const SETTLED_SHARE: f64 = 0.55;

/// Which field each cover is read from; two salts are two independent
/// landscapes, so aridity and settlement are not the same patches.
const DRYNESS_SALT: u64 = 0x6172_6964_6974_7900;
const SETTLEMENT_SALT: u64 = 0x7365_7474_6c65_6400;
const TEXTURE_SALT: u64 = 0x7465_7874_7572_6500;

/// The coarsest cover patch is about three degrees of longitude across, and
/// each further octave quarters it, down to the parcels a closely framed image
/// carries. The octaves are weighted nearly alike, because land use is not one
/// region with a detail or two: the shape of a cover wanders at every scale,
/// from the region down to the parcel.
///
/// Every cell count is a power of two of cells around the world, the way a
/// Web Mercator zoom level counts its tiles.
const COARSEST_COVER_CELLS: u32 = 128;
const COVER_LACUNARITY: u32 = 4;
const COVER_OCTAVES: u32 = 5;
const COVER_PERSISTENCE: f64 = 0.85;

/// The scales the ground's texture is summed over: from a cell a degree across
/// down to one about a metre across, which is the finest detail any image this
/// service renders can resolve.
const COARSEST_TEXTURE_CELLS: u32 = 1 << 8;
const FINEST_TEXTURE_CELLS: u32 = 1 << 25;
const TEXTURE_OCTAVES: u32 = 4;
const TEXTURE_PERSISTENCE: f64 = 0.6;

/// How far the texture lightens and darkens the surface it covers, as a
/// fraction of the surface's own brightness.
const TEXTURE_CONTRAST: f64 = 0.16;

#[cfg(test)]
mod tests {
    use super::*;

    /// The cover field is a pure function of position: the same ground reports
    /// the same cover however often it is sampled.
    #[test]
    fn the_cover_of_a_position_is_stable() {
        for (lon, lat) in [
            (-123.1, 49.3),
            (0.0, 0.0),
            (13.4, 52.5),
            (77.5, 34.0),
            (-0.12, 51.5),
        ] {
            let first = cover_at(lon, lat);
            let second = cover_at(lon, lat);
            assert_eq!(
                first, second,
                "case {lon},{lat}: the cover must not change between samples"
            );
        }
    }

    /// The lattice wraps after a whole turn of longitude, so the field closes at
    /// the antimeridian: two positions a nanodegree either side of it — the same
    /// ground, written two ways — carry the same texture.
    #[test]
    fn the_texture_field_closes_at_the_antimeridian() {
        // A ground resolution far coarser than the step, so the octaves summed
        // are the same on both sides and only the position differs.
        let resolution = 0.01;
        let step = 1e-9;
        for lat in [-61.0, -12.5, 0.0, 33.0, 61.0] {
            let west = texture_at(180.0 - step, lat, resolution);
            let east = texture_at(-180.0 + step, lat, resolution);
            assert!(
                (west - east).abs() <= 1e-3,
                "case {lat}: the seam must carry one texture, got {west} west of it \
                 and {east} east of it"
            );
        }
    }

    /// Texture is summed only over the octaves an image of a given ground
    /// resolution can resolve, so a closer image carries finer detail: two
    /// neighbouring samples a metre apart differ in a metre-scale image and not
    /// in a kilometre-scale one.
    #[test]
    fn a_closer_image_resolves_finer_texture() {
        // A step of about a metre of ground, in degrees.
        let step = 1e-5;
        let (lon, lat) = (13.4, 52.5);
        let close = (texture_at(lon, lat, step) - texture_at(lon + step, lat, step)).abs();
        let wide = (texture_at(lon, lat, 1.0) - texture_at(lon + step, lat, 1.0)).abs();
        assert!(
            close > wide,
            "an image at {step} degrees per pixel must resolve more texture over a \
             {step}-degree step than one at 1 degree per pixel, got {close} and {wide}"
        );
    }
}
