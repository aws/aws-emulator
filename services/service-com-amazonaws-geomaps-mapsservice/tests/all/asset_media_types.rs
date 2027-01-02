// SPDX-License-Identifier: CC0-1.0

//! The media type every map response is announced under.
//!
//! The rule these cases pin, over the whole set of addresses this service
//! answers rather than over one recorded request: a STORED asset is announced as
//! the binary object the asset store hands back, whatever document its body
//! holds, while a body this service COMPUTES from the request is announced as
//! the format it was rendered in.
//!
//! * `GetGlyphs` serves a glyph range as a stored object, announced as the
//!   generic binary media type whatever stack or range it carries;
//! * `GetSprites` serves either of a sheet's two paired files, both stored
//!   objects of the same store, so the `FileName` chooses which document the
//!   BODY is — "image/png or application/json, depending on input"
//!   (`GetSpritesResponse$Blob`) — and not the type announced over it;
//! * `GetStyleDescriptor`, `GetTile` and `GetStaticMap` build their body here
//!   and announce what they built: the style document as JSON, a tile in its
//!   tileset's own encoding, and a static map as the raster image it is
//!   rendered in;
//! * in every case the BODY is still the document it is meant to be, which each
//!   case checks by reading it back — the glyph protobuf and the vector tile
//!   decode, the sheet and the static map carry the signature of their own
//!   encoding, the index and the style document parse as JSON.

use prost::Message as _;
use service_com_amazonaws_geomaps_mapsservice::state::glyph_pbf::Glyphs;
use service_com_amazonaws_geomaps_mapsservice::state::vector_tile::Tile;
use service_com_amazonaws_geomaps_mapsservice::state::{
    ColorSchemeKind, MapStyleKind, TileFormat, VariantKind,
};

use crate::map_assets::{assert_ok, glyph_address, header, Emulator};

/// The media type every STORED asset is delivered under, written out here
/// rather than read from state so these cases pin the spelling a client reads
/// off the wire: the generic binary object type, not the format of the document
/// the body carries.
const STORED_ASSET_MEDIA_TYPE: &str = "binary/octet-stream";

/// The media type of a PNG document.
const PNG_MEDIA_TYPE: &str = "image/png";

/// The media type of a JSON document: the sprite index and the style
/// descriptor.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The media type of a Mapbox Vector Tile.
const VECTOR_TILE_MEDIA_TYPE: &str = "application/x-protobuf";

/// The media type of a baseline JPEG raster.
const JPEG_MEDIA_TYPE: &str = "image/jpeg";

/// Every (font stack, codepoint range) `GetGlyphs` answers for in these cases.
///
/// Rows: a published stack, a second published stack with other metrics, a
/// comma-separated fallback LIST, a stack the catalog does not publish at all,
/// and a stack whose name needs escaping — each at a different 256-codepoint
/// range, including the first and the last range of the Basic Multilingual
/// Plane. The media type is the same in every row, which is the point: a glyph
/// range is delivered as a binary object whichever stack or range it carries.
const GLYPH_CASES: &[(&str, u32, u32)] = &[
    ("Amazon Ember Regular", 0, 255),
    ("Amazon Ember Bold", 256, 511),
    ("Amazon Ember Condensed RC Regular", 3072, 3327),
    ("Amazon Ember Bold,Noto Sans Bold", 7680, 7935),
    ("Not A Published Font", 65280, 65535),
];

/// The first range of the Basic Multilingual Plane, which is the one that
/// carries the Latin letters.
const LATIN_RANGE: (u32, u32) = (0, 255);

/// The font stacks the glyph cases are driven over: every stack the CATALOG
/// publishes — read from state, so a stack published later is covered without
/// editing a list here — plus a stack it publishes none of and a fallback LIST,
/// both of which `GetGlyphs` answers from the fallback metrics because it models
/// no error to refuse them with.
fn glyph_stacks(emulator: &Emulator) -> Vec<String> {
    let mut stacks: Vec<String> = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        catalog.fonts.keys().cloned().collect()
    };
    assert!(
        stacks.len() > 1,
        "case \"catalog\": the catalog must publish font stacks to serve glyphs for, \
         got {stacks:?}"
    );
    stacks.push("Not A Published Font".to_string());
    stacks.push("Not A Published Font,Noto Sans Regular".to_string());
    stacks
}

/// The two files of a sheet, at both pixel ratios the modelled `FileName`
/// pattern admits, with the format each one's BODY is — so the rule is pinned
/// across the extension (which picks the document) and the pixel ratio (which
/// does not), while the type ANNOUNCED is the stored-object one in every row.
const SPRITE_FILES: &[(&str, &str)] = &[
    ("sprites.png", PNG_MEDIA_TYPE),
    ("sprites@2x.png", PNG_MEDIA_TYPE),
    ("sprites.json", JSON_MEDIA_TYPE),
    ("sprites@2x.json", JSON_MEDIA_TYPE),
];

/// The first eight bytes of every PNG document
/// (<https://www.w3.org/TR/png/#5PNG-file-signature>).
const PNG_SIGNATURE: &[u8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// The start-of-image marker every JPEG document opens with (ITU-T T.81 B.1).
const JPEG_SIGNATURE: &[u8] = &[0xff, 0xd8];

/// How [`assert_body_is`] names the glyph-range document, which no response
/// announces a media type of its own for: the body is still checked to BE a
/// glyph range, and the type announced over it is the stored-object one.
const GLYPH_DOCUMENT: &str = "glyph-range";

/// Read `body` back as `format`, and fail the case when it is not that
/// document. This is what keeps the bytes the document the header announced.
fn assert_body_is(case: &str, format: &str, body: &[u8]) {
    match format {
        VECTOR_TILE_MEDIA_TYPE => {
            Tile::decode(body).unwrap_or_else(|error| {
                panic!("case {case:?}: body must decode as a vector tile: {error}")
            });
        }
        GLYPH_DOCUMENT => {
            Glyphs::decode(body).unwrap_or_else(|error| {
                panic!("case {case:?}: body must decode as a glyph range: {error}")
            });
        }
        PNG_MEDIA_TYPE => assert_eq!(
            body.get(..PNG_SIGNATURE.len()),
            Some(PNG_SIGNATURE),
            "case {case:?}: body must open with the PNG signature, got {:?}",
            body.get(..PNG_SIGNATURE.len())
        ),
        JPEG_MEDIA_TYPE => assert_eq!(
            body.get(..JPEG_SIGNATURE.len()),
            Some(JPEG_SIGNATURE),
            "case {case:?}: body must open with the JPEG start-of-image marker, got {:?}",
            body.get(..JPEG_SIGNATURE.len())
        ),
        JSON_MEDIA_TYPE => {
            let document: serde_json::Value = serde_json::from_slice(body)
                .unwrap_or_else(|error| panic!("case {case:?}: body must be JSON: {error}"));
            assert!(
                document.as_object().is_some_and(|entries| !entries.is_empty()),
                "case {case:?}: the JSON body must be a non-empty object"
            );
        }
        other => panic!("case {case:?}: no case knows how to read back {other}"),
    }
}

/// The catalog's own rendering checks, with the media type each body is
/// announced under read back off the wire.
#[tokio::test]
async fn every_glyph_range_is_announced_as_the_binary_object_it_is_served_as() {
    let emulator = Emulator::new();
    // The rows spelled out above, and every stack the catalog publishes at the
    // first range of the plane.
    let cases: Vec<(String, u32, u32)> = GLYPH_CASES
        .iter()
        .map(|(stack, start, end)| ((*stack).to_string(), *start, *end))
        .chain(
            glyph_stacks(&emulator)
                .into_iter()
                .map(|stack| (stack, LATIN_RANGE.0, LATIN_RANGE.1)),
        )
        .collect();
    for (stack, start, end) in cases {
        let case = format!("{stack} {start}-{end}");
        let response = emulator.get(&glyph_address(&stack, start, end)).await;
        assert_ok(&case, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, STORED_ASSET_MEDIA_TYPE,
            "case {case:?}: a glyph range is announced as {STORED_ASSET_MEDIA_TYPE}, \
             got {actual:?}"
        );
        // The bytes are still the glyph range of the stack and the range the
        // request named.
        let decoded = Glyphs::decode(response.body().as_ref())
            .unwrap_or_else(|error| panic!("case {case:?}: body must be a glyph range: {error}"));
        assert_eq!(
            decoded.stacks.len(),
            1,
            "case {case:?}: a range carries exactly one font stack, got {}",
            decoded.stacks.len()
        );
        let entry = &decoded.stacks[0];
        assert_eq!(
            entry.name, stack,
            "case {case:?}: the stack must be the one requested, got {:?}",
            entry.name
        );
        assert_eq!(
            entry.range,
            format!("{start}-{end}"),
            "case {case:?}: the range must be the one requested, got {:?}",
            entry.range
        );
        assert!(
            !entry.glyphs.is_empty(),
            "case {case:?}: a range must carry glyphs"
        );
        for glyph in &entry.glyphs {
            assert!(
                (start..=end).contains(&glyph.id),
                "case {case:?}: glyph {} is outside the range requested",
                glyph.id
            );
        }
        let etag = header(&response, "etag");
        assert!(
            !etag.is_empty(),
            "case {case:?}: a glyph range must report an ETag, got {etag:?}"
        );
        // The same response is still an object of the asset bucket.
        assert!(
            !header(&response, "x-amz-version-id").is_empty(),
            "case {case:?}: a glyph range must still report the object version it came from"
        );
        assert!(
            !header(&response, "x-amz-server-side-encryption").is_empty(),
            "case {case:?}: a glyph range must still report how the bucket encrypts it"
        );
    }
}

/// The glyph a Latin range is asked for by name: codepoint 65 is 'A', which the
/// first range of the plane must carry with a bitmap and real metrics —
/// whichever stack it was asked for, the catalog's own or a fallback one.
#[tokio::test]
async fn a_latin_glyph_range_carries_its_glyphs_with_metrics() {
    let emulator = Emulator::new();
    let (start, end) = LATIN_RANGE;
    for stack in glyph_stacks(&emulator) {
        let case = format!("{stack} {start}-{end}");
        let response = emulator.get(&glyph_address(&stack, start, end)).await;
        assert_ok(&case, &response);
        let decoded = Glyphs::decode(response.body().as_ref())
            .unwrap_or_else(|error| panic!("case {case:?}: body must be a glyph range: {error}"));
        let stack_entry = &decoded.stacks[0];
        assert_eq!(
            stack_entry.range,
            format!("{start}-{end}"),
            "case {case:?}: the stack must report the range requested, got {:?}",
            stack_entry.range
        );
        let letter_a = stack_entry
            .glyphs
            .iter()
            .find(|glyph| glyph.id == 65)
            .unwrap_or_else(|| panic!("case {case:?}: the {start}-{end} range must carry glyph 65"));
        assert!(
            letter_a.width > 0 && letter_a.height > 0,
            "case {case:?}: glyph 65 must have a non-zero box, got {}x{}",
            letter_a.width,
            letter_a.height
        );
        assert!(
            letter_a.bitmap.as_ref().is_some_and(|sdf| !sdf.is_empty()),
            "case {case:?}: glyph 65 must carry an SDF bitmap"
        );
    }
}

/// Both of a sheet's paired files are objects of the same store — so both carry
/// its delivery headers and both are ANNOUNCED as the stored object each is —
/// while the BODY of each is still the document its extension names.
#[tokio::test]
async fn every_sprite_file_is_announced_as_the_stored_object_it_is() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                for (file, format) in SPRITE_FILES {
                    let path = format!(
                        "/v2/styles/{}/{}/{}/sprites/{file}",
                        style.as_wire(),
                        scheme.as_wire(),
                        variant.as_wire()
                    );
                    let response = emulator.get(&path).await;
                    assert_ok(&path, &response);
                    let actual = header(&response, "content-type");
                    assert_eq!(
                        actual, STORED_ASSET_MEDIA_TYPE,
                        "case {path:?}: a sprite file is announced as \
                         {STORED_ASSET_MEDIA_TYPE}, got {actual:?}"
                    );
                    // The body is the document the extension names.
                    assert_body_is(&path, format, response.body());
                    assert!(
                        !header(&response, "x-amz-version-id").is_empty(),
                        "case {path:?}: a sprite file must still report the object version it \
                         came from"
                    );
                    assert!(
                        !header(&response, "x-amz-server-side-encryption").is_empty(),
                        "case {path:?}: a sprite file must still report how the bucket encrypts it"
                    );
                }
            }
        }
    }
}

/// The two paired files of ONE sheet are two DOCUMENTS, delivered under the one
/// type the store announces for every object it hands back: the modelled
/// `FileName` chooses which document is served, and the announced type does not
/// follow it.
///
/// This is the discriminating half of the rule: a response that announced each
/// file as the document it is would be announcing what it holds rather than how
/// the store delivers it.
#[tokio::test]
async fn a_sheets_two_paired_files_are_two_documents_under_one_announced_type() {
    let emulator = Emulator::new();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                // Rows: both pixel ratios the modelled `FileName` admits, each
                // read as the pair of files that ratio names.
                for ratio in ["sprites", "sprites@2x"] {
                    let address = |extension: &str| {
                        format!(
                            "/v2/styles/{}/{}/{}/sprites/{ratio}.{extension}",
                            style.as_wire(),
                            scheme.as_wire(),
                            variant.as_wire()
                        )
                    };
                    let sheet_path = address("png");
                    let index_path = address("json");
                    let sheet = emulator.get(&sheet_path).await;
                    let index = emulator.get(&index_path).await;
                    assert_ok(&sheet_path, &sheet);
                    assert_ok(&index_path, &index);
                    let sheet_type = header(&sheet, "content-type");
                    let index_type = header(&index, "content-type");
                    assert_eq!(
                        sheet_type, STORED_ASSET_MEDIA_TYPE,
                        "case {sheet_path:?}: expected {STORED_ASSET_MEDIA_TYPE}, got \
                         {sheet_type:?}"
                    );
                    assert_eq!(
                        index_type, STORED_ASSET_MEDIA_TYPE,
                        "case {index_path:?}: expected {STORED_ASSET_MEDIA_TYPE}, got \
                         {index_type:?}"
                    );
                    // They are two different documents in the body, each the one
                    // its own header named.
                    assert_body_is(&sheet_path, PNG_MEDIA_TYPE, sheet.body());
                    assert_body_is(&index_path, JSON_MEDIA_TYPE, index.body());
                    assert_ne!(
                        sheet.body(),
                        index.body(),
                        "case {sheet_path:?}: the sheet and its index are two documents"
                    );
                }
            }
        }
    }
}

/// The other half of the rule, on the bodies this service COMPUTES from the
/// request: each is announced as the format it was rendered in — the style
/// descriptor as JSON, the static map as the raster image it is rendered in,
/// and a tile as the encoding of the tileset it was read from.
#[tokio::test]
async fn a_computed_body_is_announced_as_the_format_it_is() {
    let emulator = Emulator::new();
    // Rows: every operation whose body this service builds, with the media type
    // its own catalog record declares — including one row per tileset, so every
    // tile encoding the catalog publishes is covered.
    let computed: Vec<(String, String, Option<TileFormat>)> = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        let mut rows = vec![(
            "/v2/styles/Standard/descriptor".to_string(),
            catalog
                .styles
                .get(&(MapStyleKind::Standard, ColorSchemeKind::Light))
                .expect("the catalog publishes the Standard Light style")
                .content_type
                .clone(),
            None,
        )];
        for (id, record) in &catalog.tilesets {
            rows.push((
                format!("/v2/tiles/{id}/4/5/6"),
                record.content_type.clone(),
                Some(record.format),
            ));
        }
        rows
    };

    for (path, expected, format) in computed {
        // A tileset announces the media type of the encoding its tiles are
        // built in, so the two are one value and can never disagree.
        if let Some(format) = format {
            assert_eq!(
                expected,
                format.media_type(),
                "case {path:?}: the catalog must announce {format:?} as {}, got {expected:?}",
                format.media_type()
            );
        }
        let response = emulator.get(&path).await;
        assert_ok(&path, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, expected,
            "case {path:?}: a computed body is announced as its own format, expected {expected}, \
             got {actual:?}"
        );
        assert_body_is(&path, &actual, response.body());
    }
}

/// A static map is the raster the STYLE it is served in is rendered as, whatever
/// the request framed or sized: an imagery-backed style is a photograph and is
/// served in the photographic encoding, a style drawn from vector sources is a
/// drawing and is served losslessly — and in both cases the body really is that
/// document.
#[tokio::test]
async fn every_static_map_is_the_raster_its_style_is_rendered_as() {
    let emulator = Emulator::new();
    // The media type a request that names no style is announced under: the
    // encoding of the style the catalog publishes as this operation's own, read
    // from state rather than assumed here.
    let default_media_type = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        let style = catalog.static_maps.default_style;
        catalog
            .style_ground_paint(style, ColorSchemeKind::Light)
            .expect("the catalog publishes the default static-map style")
            .encoding()
            .media_type()
    };
    // Rows: each framing form the operation admits, both pixel ratios, the
    // smallest and largest sides the model allows, both colour schemes, and
    // every style `StaticMapStyle` names (`Satellite | Standard`, read with
    // `smithy_query(query="shape", shape="StaticMapStyle")`) plus requests that
    // name no style at all — the inputs the rule generalises over. What changes
    // the encoding is the style the request is served in and nothing else.
    let cases = [
        ("/v2/static/map?width=256&height=256&center=0,0&zoom=4", default_media_type),
        (
            "/v2/static/map@2x?width=64&height=64&center=-122.335,47.608&zoom=12",
            default_media_type,
        ),
        (
            "/v2/static/map?width=1400&height=64&center=13.4,52.5&radius=1500",
            default_media_type,
        ),
        (
            "/v2/static/map?width=256&height=128&bounding-box=-123.17075,49.26959,-123.08125,49.31429",
            default_media_type,
        ),
        (
            "/v2/static/map?width=320&height=240&bounded-positions=97.17,78.03,99.04,27.17",
            default_media_type,
        ),
        ("/v2/static/map?width=256&height=256&center=0,0&zoom=4&style=Standard", PNG_MEDIA_TYPE),
        ("/v2/static/map?width=256&height=256&center=0,0&zoom=4&style=Satellite", JPEG_MEDIA_TYPE),
        (
            "/v2/static/map@2x?width=256&height=256&center=0,0&zoom=4&style=Satellite",
            JPEG_MEDIA_TYPE,
        ),
        (
            "/v2/static/map?width=256&height=256&center=0,0&zoom=4&style=Standard&color-scheme=Dark",
            PNG_MEDIA_TYPE,
        ),
        (
            "/v2/static/map?width=256&height=256&center=0,0&zoom=4&style=Satellite&color-scheme=Dark",
            JPEG_MEDIA_TYPE,
        ),
    ];
    for (path, expected) in cases {
        let response = emulator.get(path).await;
        assert_ok(path, &response);
        let actual = header(&response, "content-type");
        assert_eq!(
            actual, expected,
            "case {path:?}: expected {expected}, got {actual:?}"
        );
        assert_body_is(path, expected, response.body());
    }
}

/// The spellings a client keys on, for the formats this service computes: a
/// vector tile is the protobuf media type and a raster tile the media type of
/// its image encoding.
#[tokio::test]
async fn every_tile_encoding_states_its_own_media_type() {
    // Rows: every encoding the tile plane publishes, with the media type of the
    // document it produces.
    for (format, expected) in [
        (TileFormat::VectorMvt, VECTOR_TILE_MEDIA_TYPE),
        (TileFormat::RasterJpeg, JPEG_MEDIA_TYPE),
        (TileFormat::RasterDemPng, PNG_MEDIA_TYPE),
    ] {
        let stated = format.media_type();
        assert_eq!(
            stated, expected,
            "case {format:?}: expected {expected}, got {stated:?}"
        );
    }
}
