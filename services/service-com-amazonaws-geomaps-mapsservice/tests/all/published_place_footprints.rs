// SPDX-License-Identifier: CC0-1.0

//! The footprint the sprite index reports for a place (point-of-interest) icon.
//!
//! The rule these cases pin, over the whole sheet rather than over one recorded
//! entry: every entry of the index carries the rectangle of THAT icon's own
//! published artwork — a family's square is the figure of the icons drawn at it,
//! not a grid every member is reported on — and an entry's `x` is the running
//! sum of the widths of the entries packed before it on its row, so an icon the
//! published sheet draws a pixel wider moves every entry listed after it on that
//! row by that pixel.
//!
//! The footprints the rows below carry are catalog data, read from the
//! `sprites.json` index the Maps asset endpoint publishes for a sheet — the icon
//! catalog `GetSprites`' own model documentation points at ("Style iconography
//! with sprites" in the Amazon Location Service Developer Guide), the same
//! source the catalog in `state.rs` states for every other published figure.
//!
//! The harness is `map_assets.rs`'s (one engine, one router, real HTTP
//! requests); automod compiles both as modules of the one test target.

use std::collections::BTreeMap;

use service_com_amazonaws_geomaps_mapsservice::state::{
    ColorSchemeKind, MapStyleKind, VariantKind, PLACE_ICON_BOX,
};

use crate::map_assets::{assert_ok, header, Emulator};

/// The media type every stored sprite file is delivered under, asserted here too
/// so a suite about the index's CONTENT also reads the wire it arrived on.
const STORED_ASSET_MEDIA_TYPE: &str = "binary/octet-stream";

/// Published place-icon footprints at `pixelRatio` 1: the icons this catalog
/// publishes at a rectangle of their own, and icons of the same family that are
/// published at the family's square.
///
/// Rows differ along what the rule generalises over — an icon wider than it is
/// tall, one taller and wider than the family's square, one narrower in both,
/// one a pixel larger in both, and two drawn at the family's own square — and
/// none of them is the family's square in every row, which is what a uniform
/// grid would make them.
const PUBLISHED_PLACE_FOOTPRINTS: &[(&str, u32, u32)] = &[
    ("oneway", 50, 29),
    ("other", 32, 32),
    ("bicycle", 22, 20),
    ("bus", 20, 20),
    ("entrance", 20, 20),
    ("truck-parking", 22, 22),
    ("accommodation", PLACE_ICON_BOX, PLACE_ICON_BOX),
    ("airport", PLACE_ICON_BOX, PLACE_ICON_BOX),
    ("truck-services", PLACE_ICON_BOX, PLACE_ICON_BOX),
];

/// One entry of the index: the rectangle it reports and the ratio it is measured
/// in.
#[derive(Debug, Clone, Copy)]
struct Entry {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    pixel_ratio: u32,
}

/// Read the sprite index of one sheet, entry by entry.
async fn sprite_index(emulator: &Emulator, path: &str) -> BTreeMap<String, Entry> {
    let response = emulator.get(path).await;
    assert_ok(path, &response);
    let announced = header(&response, "content-type");
    assert_eq!(
        announced, STORED_ASSET_MEDIA_TYPE,
        "case {path:?}: a sprite file is announced as {STORED_ASSET_MEDIA_TYPE}, got {announced:?}"
    );
    let document: serde_json::Value = serde_json::from_slice(response.body())
        .unwrap_or_else(|error| panic!("case {path:?}: the index must be JSON, got {error}"));
    let entries = document
        .as_object()
        .unwrap_or_else(|| panic!("case {path:?}: the index must be a JSON object"));
    let mut index = BTreeMap::new();
    for (name, entry) in entries {
        let member = |key: &str| {
            entry
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or_else(|| {
                    panic!("case {path:?}: entry {name:?} must report {key}, got {entry}")
                }) as u32
        };
        index.insert(
            name.clone(),
            Entry {
                x: member("x"),
                y: member("y"),
                width: member("width"),
                height: member("height"),
                pixel_ratio: member("pixelRatio"),
            },
        );
    }
    index
}

/// The address of one sheet's index file.
fn index_path(
    style: MapStyleKind,
    scheme: ColorSchemeKind,
    variant: VariantKind,
    file: &str,
) -> String {
    format!(
        "/v2/styles/{}/{}/{}/sprites/{file}",
        style.as_wire(),
        scheme.as_wire(),
        variant.as_wire()
    )
}

/// Every published place icon is reported at its own footprint, at both pixel
/// ratios and on every sheet the catalog publishes.
#[tokio::test]
async fn a_place_icon_is_reported_at_its_own_published_footprint() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                // Both pixel ratios: the `@2x` sheet is the same sheet drawn
                // twice the size, so every published figure doubles with it.
                for (file, ratio) in [("sprites.json", 1_u32), ("sprites@2x.json", 2)] {
                    let path = index_path(style, scheme, variant, file);
                    let index = sprite_index(&emulator, &path).await;
                    for (name, width, height) in PUBLISHED_PLACE_FOOTPRINTS {
                        let case = format!("{path} {name}");
                        let entry = index
                            .get(*name)
                            .unwrap_or_else(|| panic!("case {case:?}: the index must list {name}"));
                        assert_eq!(
                            (entry.width, entry.height, entry.pixel_ratio),
                            (width * ratio, height * ratio, ratio),
                            "case {case:?}: expected {}x{} at pixelRatio {ratio}, got {}x{} at \
                             pixelRatio {}",
                            width * ratio,
                            height * ratio,
                            entry.width,
                            entry.height,
                            entry.pixel_ratio
                        );
                    }
                }
            }
        }
    }
}

/// The index is not a grid: the icons of the place family alone are reported at
/// several different rectangles, which is what makes the table above a reading
/// of published artwork rather than of one square.
#[tokio::test]
async fn the_place_family_is_published_at_several_rectangles() {
    let emulator = Emulator::new();
    let path = index_path(
        MapStyleKind::Standard,
        ColorSchemeKind::Light,
        VariantKind::Default,
        "sprites.json",
    );
    let index = sprite_index(&emulator, &path).await;
    let mut shapes: std::collections::BTreeSet<(u32, u32)> = std::collections::BTreeSet::new();
    for (name, _, _) in PUBLISHED_PLACE_FOOTPRINTS {
        if let Some(entry) = index.get(*name) {
            shapes.insert((entry.width, entry.height));
        }
    }
    assert!(
        shapes.len() >= 4,
        "case {path:?}: the place icons this catalog publishes must carry several \
         rectangles, got {shapes:?}"
    );
}

/// Every entry's `x` is the running sum of the widths listed before it on its
/// row — checked over every entry of every published sheet, so an entry whose
/// own width is wrong is visible as the offset of everything after it.
#[tokio::test]
async fn an_offset_is_the_running_sum_of_the_widths_before_it() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for (file, ratio) in [("sprites.json", 1_u32), ("sprites@2x.json", 2)] {
                let path = index_path(style, scheme, VariantKind::Default, file);
                let index = sprite_index(&emulator, &path).await;
                // The entries of one row, in the order they are packed: a row is
                // the entries that share a `y`, and they abut left to right.
                let mut rows: BTreeMap<u32, Vec<(String, Entry)>> = BTreeMap::new();
                for (name, entry) in &index {
                    rows.entry(entry.y).or_default().push((name.clone(), *entry));
                }
                assert!(
                    rows.len() > 1,
                    "case {path:?}: a published sheet wraps onto more than one row, got {} row(s)",
                    rows.len()
                );
                for (y, row) in &mut rows {
                    row.sort_by_key(|(_, entry)| entry.x);
                    let mut reach = 0;
                    for (name, entry) in row.iter() {
                        let case = format!("{path} {name}");
                        assert_eq!(
                            entry.x, reach,
                            "case {case:?}: row {y} must abut at {reach}, got {}",
                            entry.x
                        );
                        assert_eq!(
                            entry.pixel_ratio, ratio,
                            "case {case:?}: expected pixelRatio {ratio}, got {}",
                            entry.pixel_ratio
                        );
                        reach += entry.width;
                    }
                }
            }
        }
    }
}

/// The two lorry signs listed after the lorry park open a pixel later than the
/// family's square would put them, because the park is published a pixel wider
/// than that square: the offsets of the tail of a row follow the published
/// widths before it, not a grid.
///
/// The same relation as the case above, read at the one place where a published
/// footprint and the family's square disagree — which is where a grid and the
/// published packing part company.
#[tokio::test]
async fn an_oversized_icon_moves_every_entry_after_it_on_its_row() {
    let emulator = Emulator::new();
    let path = index_path(
        MapStyleKind::Standard,
        ColorSchemeKind::Light,
        VariantKind::Default,
        "sprites.json",
    );
    let index = sprite_index(&emulator, &path).await;
    let entry = |name: &str| {
        *index
            .get(name)
            .unwrap_or_else(|| panic!("case {path:?}: the index must list {name}"))
    };
    let park = entry("truck-parking");
    let services = entry("truck-services");
    let weigh_station = entry("truck-weigh-station");
    assert!(
        park.width > PLACE_ICON_BOX,
        "case {path:?}: the lorry park is published wider than the family's square, got {}",
        park.width
    );
    assert_eq!(
        (services.y, weigh_station.y),
        (park.y, park.y),
        "case {path:?}: the three lorry entries are packed on one row, got y {} and {} against {}",
        services.y,
        weigh_station.y,
        park.y
    );
    assert_eq!(
        services.x,
        park.x + park.width,
        "case {path:?}: truck-services must open at the park's reach {}, got {}",
        park.x + park.width,
        services.x
    );
    assert_eq!(
        weigh_station.x,
        services.x + services.width,
        "case {path:?}: truck-weigh-station must open at {}, got {}",
        services.x + services.width,
        weigh_station.x
    );
}
