// SPDX-License-Identifier: CC0-1.0

//! The basemap a rendered map image draws: the features the tile plane serves
//! for the tiles the frame covers.
//!
//! A map client renders a vector map by reading the tiles over its viewport and
//! drawing their features in the style's colours, and a static map is that same
//! render made server-side. This module does exactly that: for each tile of the
//! frame it asks the tile plane for the very bytes `GetTile` would answer with
//! ([`super::assets::tile_bytes`]), decodes them, and draws the features it
//! finds. Nothing about the features is restated here, so the map a frame shows
//! and the tiles a client would fetch for the same ground can never disagree.

use super::assets::{merc_x, merc_y, tile_bytes, thick_line, Envelope, TileCoord};
use super::canvas::Canvas;
use super::vector_tile::{decode_geometry, decode_tile, GeomType};
use super::{
    Hsla, Palette, TilesetRecord, ADMIN_LAYER, BUILDING_LAYER, CONTOUR_LAYER, GROUND_LAYER,
    LANDUSE_LAYER, LOGISTICS_LAYER, POI_LAYER, ROAD_LAYER, TRAFFIC_FLOW_LAYER,
    TRAFFIC_INCIDENT_LAYER, TRANSIT_LAYER, WATER_LAYER,
};

/// Draw the basemap of `envelope` onto `canvas`.
///
/// `frame` is the drawable area in device pixels and `inset` the border kept
/// clear around it; `pixel_ratio` scales a feature's stroke, so a feature stays
/// one style pixel wide whatever device it is drawn for.
pub fn draw_frame(
    canvas: &mut Canvas,
    palette: &Palette,
    tileset: &TilesetRecord,
    envelope: Envelope,
    frame: (u32, u32),
    inset: u32,
    pixel_ratio: u32,
) {
    let (frame_width, frame_height) = frame;
    let stroke = pixel_ratio.max(1);
    // The rectangle a feature may be drawn in: the frame, which `padding` keeps
    // a border clear around. A feature's ink is clipped to it, so a way leaving
    // the frame stops at its edge instead of landing in the border.
    let clip = Rect {
        left: i64::from(inset),
        top: i64::from(inset),
        right: i64::from(inset) + i64::from(frame_width) - 1,
        bottom: i64::from(inset) + i64::from(frame_height) - 1,
    };
    for coord in frame_tiles(envelope, frame_width, tileset) {
        let Some(tile_envelope) = coord.envelope() else {
            continue;
        };
        let Ok(tile) = decode_tile(&tile_bytes(tileset, coord, &[])) else {
            continue;
        };
        for layer in &tile.layers {
            let ink = layer_ink(palette, &layer.name);
            let extent = f64::from(layer.extent.max(1));
            for feature in &layer.features {
                let kind = GeomType::try_from(feature.r#type).unwrap_or(GeomType::Unknown);
                for path in decode_geometry(&feature.geometry) {
                    // A feature's coordinates are measured on its layer's extent
                    // grid over the tile's own ground, so they reach the image
                    // through the ground: extent -> position -> pixel.
                    let points: Vec<(i64, i64)> = path
                        .iter()
                        .map(|(x, y)| {
                            let position = tile_envelope.unproject_fraction(
                                f64::from(*x) / extent,
                                f64::from(*y) / extent,
                            );
                            let (px, py) = envelope.project(position, frame_width, frame_height);
                            (
                                px.saturating_add(i64::from(inset)),
                                py.saturating_add(i64::from(inset)),
                            )
                        })
                        .collect();
                    match kind {
                        GeomType::Point => {
                            for (px, py) in points {
                                // A point's mark is drawn whole or not at all, so
                                // it never bleeds into the border either.
                                if clip.holds_disc((px, py), stroke) {
                                    canvas.disc(px, py, stroke, ink.rgba());
                                }
                            }
                        }
                        // A way is drawn as a casing with the carriageway over
                        // it, which is how a published style draws one: two
                        // layers, the lower one wider and darker.
                        GeomType::LineString => {
                            stroke_path(
                                canvas,
                                &points,
                                ink.darker(CASING_DARKEN),
                                2 * stroke,
                                false,
                                clip,
                            );
                            stroke_path(canvas, &points, ink, stroke, false, clip);
                        }
                        // A surface is drawn by its edge, so the ground it
                        // covers stays visible under it the way a translucent
                        // published fill leaves it.
                        GeomType::Polygon => {
                            stroke_path(canvas, &points, ink, stroke, true, clip)
                        }
                        GeomType::Unknown => {}
                    }
                }
            }
        }
    }
}

/// The pixel rectangle a render may draw a feature in, inclusive of its edges.
#[derive(Debug, Clone, Copy)]
struct Rect {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl Rect {
    /// Whether a point lies inside.
    fn holds(self, (x, y): (i64, i64)) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    /// Whether a disc of `radius` around a point lies entirely inside.
    fn holds_disc(self, (x, y): (i64, i64), radius: u32) -> bool {
        let radius = i64::from(radius);
        self.holds((x - radius, y - radius)) && self.holds((x + radius, y + radius))
    }

    /// `from`-`to` clipped to this rectangle (Liang-Barsky), or `None` when the
    /// segment misses it entirely.
    fn clip(self, from: (i64, i64), to: (i64, i64)) -> Option<((i64, i64), (i64, i64))> {
        let (x0, y0) = (from.0 as f64, from.1 as f64);
        let (dx, dy) = (to.0 as f64 - x0, to.1 as f64 - y0);
        let mut enter = 0.0_f64;
        let mut leave = 1.0_f64;
        for (edge, distance) in [
            (-dx, x0 - self.left as f64),
            (dx, self.right as f64 - x0),
            (-dy, y0 - self.top as f64),
            (dy, self.bottom as f64 - y0),
        ] {
            if edge == 0.0 {
                // Parallel to this edge: wholly inside it, or wholly out.
                if distance < 0.0 {
                    return None;
                }
                continue;
            }
            let crossing = distance / edge;
            if edge < 0.0 {
                if crossing > leave {
                    return None;
                }
                enter = enter.max(crossing);
            } else {
                if crossing < enter {
                    return None;
                }
                leave = leave.min(crossing);
            }
        }
        let point = |t: f64| {
            (
                (x0 + t * dx)
                    .round()
                    .clamp(self.left as f64, self.right as f64) as i64,
                (y0 + t * dy)
                    .round()
                    .clamp(self.top as f64, self.bottom as f64) as i64,
            )
        };
        Some((point(enter), point(leave)))
    }
}

/// Stroke one path, closing it back to its first point when it is a ring, with
/// every segment clipped to `clip`.
fn stroke_path(
    canvas: &mut Canvas,
    points: &[(i64, i64)],
    ink: Hsla,
    thickness: u32,
    closed: bool,
    clip: Rect,
) {
    let mut segment = |from: (i64, i64), to: (i64, i64)| {
        if let Some((from, to)) = clip.clip(from, to) {
            thick_line(canvas, from, to, ink.rgba(), thickness);
        }
    };
    for pair in points.windows(2) {
        segment(pair[0], pair[1]);
    }
    if closed {
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            if first != last {
                segment(*last, *first);
            }
        }
    }
}

/// The colour the palette draws one TILE layer's features in.
///
/// Each layer is drawn from the palette entry its own features belong to — the
/// water surface, the carriageway, the track, the footprint, the annotation —
/// so a scheme's colours decide the map's look here exactly as they do in the
/// published style document.
fn layer_ink(palette: &Palette, layer: &str) -> Hsla {
    match layer {
        WATER_LAYER => palette.water,
        ROAD_LAYER | LOGISTICS_LAYER => palette.road,
        TRANSIT_LAYER => palette.rail,
        BUILDING_LAYER => palette.building,
        POI_LAYER => palette.marker,
        ADMIN_LAYER => palette.label,
        TRAFFIC_FLOW_LAYER | TRAFFIC_INCIDENT_LAYER => palette.marker,
        GROUND_LAYER | LANDUSE_LAYER => palette.land.darker(LAND_EDGE_DARKEN),
        CONTOUR_LAYER => palette.graticule,
        // A layer of a caller's own tileset: drawn in the colour the published
        // styles draw their reference lines in.
        _ => palette.graticule,
    }
}

/// The tiles `envelope` covers, at the zoom whose tile grid matches the ground
/// resolution an image `width` pixels across is drawn at — the zoom a client
/// would ask this tileset for — held inside the zooms the tileset publishes.
///
/// A frame is covered by at most [`MAX_FRAME_TILES`] tiles: a frame that would
/// take more is drawn from a coarser zoom, the way a renderer reads fewer,
/// larger tiles for a wide view, so the work one render does is bounded.
fn frame_tiles(envelope: Envelope, width: u32, tileset: &TilesetRecord) -> Vec<TileCoord> {
    let mut zoom = (envelope.zoom_for(width).round() as u32)
        .clamp(tileset.min_zoom, tileset.max_zoom.max(tileset.min_zoom));
    loop {
        let coords = tiles_at(envelope, zoom);
        if coords.len() <= MAX_FRAME_TILES || zoom <= tileset.min_zoom {
            return coords;
        }
        zoom -= 1;
    }
}

/// The tile addresses at `zoom` whose ground meets `envelope`.
fn tiles_at(envelope: Envelope, zoom: u32) -> Vec<TileCoord> {
    let axis = TileCoord::axis_tiles(zoom);
    let last = axis.saturating_sub(1);
    let index = |fraction: f64| -> u64 {
        let scaled = fraction * axis as f64;
        if !scaled.is_finite() {
            return 0;
        }
        (scaled.floor().max(0.0) as u64).min(last)
    };
    let x0 = index(merc_x(envelope.min_lon));
    let x1 = index(merc_x(envelope.max_lon));
    let y0 = index(merc_y(envelope.max_lat));
    let y1 = index(merc_y(envelope.min_lat));
    let mut coords = Vec::new();
    for y in y0..=y1.max(y0) {
        for x in x0..=x1.max(x0) {
            let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
                continue;
            };
            coords.push(TileCoord { z: zoom, x, y });
            if coords.len() > MAX_FRAME_TILES {
                // Past the cap the exact count no longer matters: the caller
                // only asks whether a coarser zoom is needed.
                return coords;
            }
        }
    }
    coords
}

/// How many tiles one render reads.
const MAX_FRAME_TILES: usize = 16;

/// How many percentage points darker than the surface a way's casing is drawn,
/// and the edge of a land surface: the derivation the published documents state
/// an outline at.
const CASING_DARKEN: u8 = 8;
const LAND_EDGE_DARKEN: u8 = 10;
