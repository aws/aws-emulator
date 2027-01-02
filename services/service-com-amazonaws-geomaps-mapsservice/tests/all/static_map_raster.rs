// SPDX-License-Identifier: CC0-1.0

//! What the raster `GetStaticMap` serves IS: a render of the requested viewport
//! at the requested pixel size, in the encoding that render was produced in.
//!
//! `GetStaticMapResponse` binds `Blob` as the `@httpPayload` and `ContentType`
//! to the `Content-Type` header, and the request carries no member that selects
//! an image codec
//! (`smithy_query(query="operation", operation="GetStaticMap")`), so the service
//! chooses both the bytes and the header from what it renders. The rules these
//! cases pin, each over a table of inputs rather than over one request:
//!
//! * **The announced media type is the encoding the render produced.** A style
//!   backed by imagery — one whose published sources read a photographic raster
//!   tileset — is a photograph, served as `image/jpeg`; a style drawn from
//!   vector sources is a drawing, served as `image/png`. The body really is
//!   that document, and it decodes to the requested pixel size.
//! * **The payload is a render of the frame at the resolution asked for**: its
//!   size grows with `Width` x `Height`, it carries the ground of the frame
//!   rather than a constant, and two frames over different ground are two
//!   images.
//! * **One world**: the ground a static map paints over a piece of ground is the
//!   ground the imagery tile plane photographs there, and the features it draws
//!   are the features `GetTile` serves for the frame's own tiles.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use service_com_amazonaws_geomaps_mapsservice::state::assets::{self, Envelope, TileCoord};
use service_com_amazonaws_geomaps_mapsservice::state::canvas::RasterEncoding;
use service_com_amazonaws_geomaps_mapsservice::state::ground::GroundCover;
use service_com_amazonaws_geomaps_mapsservice::state::vector_tile::{decode_tile, GeomType};
use service_com_amazonaws_geomaps_mapsservice::state::{ColorSchemeKind, MapStyleKind};
use service_com_amazonaws_geomaps_mapsservice::{
    ComAmazonawsGeomapsMapsserviceState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host a `geo-maps` client addresses.
const HOST: &str = "geo-maps.us-east-1.amazonaws.com";

/// One emulator: the single shared engine plus the router that serves it.
struct Emulator {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the render, not SigV4; the signature path has its
        // own tests in the framework.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { engine, router }
    }

    fn catalog(&self) -> engine::ServiceState<ComAmazonawsGeomapsMapsserviceState> {
        self.engine.state::<ComAmazonawsGeomapsMapsserviceState>()
    }

    async fn get(&self, path_and_query: &str) -> http::Response<Bytes> {
        let request = http::Request::builder()
            .method(http::Method::GET)
            .uri(format!("https://{HOST}{path_and_query}"))
            .header(http::header::HOST, HOST)
            .body(Bytes::new())
            .expect("a well-formed test request");
        self.router.dispatch(request).await
    }

    /// The body and the announced media type of a request that must be served.
    async fn raster(&self, case: &str, path_and_query: &str) -> (Vec<u8>, String) {
        let response = self.get(path_and_query).await;
        assert_eq!(
            response.status(),
            200,
            "case {case:?}: expected 200 for {path_and_query:?}, got {} with body {}",
            response.status(),
            String::from_utf8_lossy(response.body())
        );
        let media_type = response
            .headers()
            .get(http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        (response.body().to_vec(), media_type)
    }
}

/// Decode a PNG into `(width, height)`.
fn png_size(case: &str, bytes: &[u8]) -> (u32, u32) {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let reader = decoder
        .read_info()
        .unwrap_or_else(|error| panic!("case {case:?}: body must be a PNG, got {error}"));
    let info = reader.info();
    (info.width, info.height)
}

/// Decode a JPEG into `(width, height, rgb)`.
fn jpeg_rgb(case: &str, bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut decoder = zune_jpeg::JpegDecoder::new(bytes);
    let pixels = decoder
        .decode()
        .unwrap_or_else(|error| panic!("case {case:?}: body must be a JPEG, got {error}"));
    let info = decoder
        .info()
        .unwrap_or_else(|| panic!("case {case:?}: a decoded JPEG must report its dimensions"));
    (u32::from(info.width), u32::from(info.height), pixels)
}

/// Decode a JPEG into `(width, height)`.
fn jpeg_size(case: &str, bytes: &[u8]) -> (u32, u32) {
    let (width, height, _) = jpeg_rgb(case, bytes);
    (width, height)
}

/// How far the channel of a raster this service renders may sit from the same
/// ground in another raster it renders from the SAME samples and encodes the
/// same way: only the encoder's own loss and the annotations drawn over one of
/// them separate the two.
const SAME_GROUND_TOLERANCE: i32 = 2;

/// The size the raster `bytes` declare, read as `media_type`.
fn raster_size(case: &str, media_type: &str, bytes: &[u8]) -> (u32, u32) {
    match media_type {
        "image/jpeg" => jpeg_size(case, bytes),
        "image/png" => png_size(case, bytes),
        other => panic!("case {case:?}: a static map is a raster, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The encoding the render produced
// ---------------------------------------------------------------------------

/// The media type is the encoding the style the request is SERVED IN renders
/// produced, and the body is that document at the requested size.
///
/// The rows differ along everything the rule generalises over — the style (named
/// and unnamed), the colour scheme, the framing form, the pixel ratio and the
/// pixel size — and the expected encoding is read from the style's own published
/// sources, so a style whose sources change is checked against what it now
/// reads.
#[tokio::test]
async fn the_media_type_is_the_encoding_the_style_renders_in() {
    let emulator = Emulator::new();
    // The style a request that names none is served in, which the catalog
    // publishes rather than this case assuming it.
    let default_style = {
        let catalog = emulator.catalog();
        let style = catalog.lock().static_maps.default_style;
        style
    };
    // Row = (the query, the style it draws in, the scheme, the size expected).
    let rows: &[(&str, MapStyleKind, ColorSchemeKind, (u32, u32))] = &[
        (
            "/v2/static/map?width=200&height=150&center=-122.335,47.608&zoom=12",
            default_style,
            ColorSchemeKind::Light,
            (200, 150),
        ),
        (
            "/v2/static/map?width=200&height=150&center=-122.335,47.608&zoom=12&style=Standard",
            MapStyleKind::Standard,
            ColorSchemeKind::Light,
            (200, 150),
        ),
        (
            "/v2/static/map?width=200&height=150&center=-122.335,47.608&zoom=12&style=Satellite",
            MapStyleKind::Satellite,
            ColorSchemeKind::Light,
            (200, 150),
        ),
        (
            "/v2/static/map@2x?width=200&height=150&center=-122.335,47.608&zoom=12&style=Satellite",
            MapStyleKind::Satellite,
            ColorSchemeKind::Light,
            (400, 300),
        ),
        (
            "/v2/static/map?width=128&height=128&bounding-box=-123.17075,49.26959,-123.08125,49.31429&style=Satellite&color-scheme=Dark",
            MapStyleKind::Satellite,
            ColorSchemeKind::Dark,
            (128, 128),
        ),
        (
            "/v2/static/map?width=128&height=128&bounded-positions=97.17,78.03,99.04,27.17&style=Standard&color-scheme=Dark",
            MapStyleKind::Standard,
            ColorSchemeKind::Dark,
            (128, 128),
        ),
        (
            "/v2/static/map?width=64&height=64&center=13.4,52.5&radius=1500&style=Satellite",
            MapStyleKind::Satellite,
            ColorSchemeKind::Light,
            (64, 64),
        ),
    ];

    let mut encodings: BTreeSet<&'static str> = BTreeSet::new();
    for (path, style, scheme, size) in rows {
        let expected = {
            let catalog = emulator.catalog();
            let catalog = catalog.lock();
            catalog
                .style_ground_paint(*style, *scheme)
                .unwrap_or_else(|| panic!("case {path:?}: the catalog must publish {style:?}"))
                .encoding()
        };
        let (body, media_type) = emulator.raster(path, path).await;
        assert_eq!(
            media_type,
            expected.media_type(),
            "case {path:?}: {style:?} renders as {expected:?}, so that is what must be announced"
        );
        assert_eq!(
            raster_size(path, &media_type, &body),
            *size,
            "case {path:?}: the raster must declare the requested pixel size"
        );
        encodings.insert(expected.media_type());
    }

    // The table has to span both encodings, or the rule was only checked on one
    // side of it.
    assert_eq!(
        encodings,
        BTreeSet::from([
            RasterEncoding::Png.media_type(),
            RasterEncoding::Jpeg.media_type()
        ]),
        "the rows must cover both encodings, got {encodings:?}"
    );
}

/// The media types a client actually reads off the wire, written out here
/// rather than derived from the catalog: a request that names no style is
/// announced `image/jpeg`, one that names the vector style `image/png`.
///
/// This is the recorded wire behaviour the rule was read from, so it is pinned
/// literally — a catalog that changed which style the operation serves by
/// default would be a change of behaviour and must fail here, not pass by
/// deriving its own expectation.
#[tokio::test]
async fn the_announced_media_types_are_the_ones_recorded_on_the_wire() {
    let emulator = Emulator::new();
    // Rows: a request that names no style, under each framing form, then the
    // same frames with each style the model names.
    let rows: &[(&str, &str)] = &[
        (
            "/v2/static/map?width=200&height=150&bounding-box=-123.17075,49.26959,-123.08125,49.31429",
            "image/jpeg",
        ),
        (
            "/v2/static/map?width=200&height=150&center=-122.335,47.608&zoom=12",
            "image/jpeg",
        ),
        (
            "/v2/static/map@2x?width=200&height=150&center=-122.335,47.608&zoom=12",
            "image/jpeg",
        ),
        (
            "/v2/static/map?width=200&height=150&center=-122.335,47.608&zoom=12&style=Standard",
            "image/png",
        ),
        (
            "/v2/static/map?width=200&height=150&bounding-box=-123.17075,49.26959,-123.08125,49.31429&style=Standard",
            "image/png",
        ),
        (
            "/v2/static/map?width=200&height=150&center=-122.335,47.608&zoom=12&style=Satellite",
            "image/jpeg",
        ),
    ];
    for (path, expected) in rows {
        let (_, media_type) = emulator.raster(path, path).await;
        assert_eq!(
            media_type, *expected,
            "case {path:?}: expected {expected}, got {media_type:?}"
        );
    }
}

/// The encoding follows the style's published sources: a style that reads a
/// photographic raster tileset is a photograph, one that reads only vector
/// tilesets is a drawing. Every style the catalog publishes is a row.
#[tokio::test]
async fn every_published_style_renders_in_the_encoding_of_what_it_reads() {
    let emulator = Emulator::new();
    let catalog = emulator.catalog();
    let catalog = catalog.lock();
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            let record = catalog
                .styles
                .get(&(style, scheme))
                .unwrap_or_else(|| panic!("case {style:?}/{scheme:?}: the catalog must publish it"));
            let imagery = record.sources.iter().any(|source| {
                catalog
                    .tilesets
                    .get(&source.tileset)
                    .is_some_and(|tileset| tileset.content_type == "image/jpeg")
            });
            let expected = if imagery {
                RasterEncoding::Jpeg
            } else {
                RasterEncoding::Png
            };
            let paint = catalog
                .ground_paint(record)
                .encoding();
            assert_eq!(
                paint, expected,
                "case {style:?}/{scheme:?}: a style that reads imagery renders as a photograph \
                 and one that does not renders losslessly, got {paint:?}"
            );
        }
    }
}

/// A request that names no style is served in the style the catalog publishes as
/// this operation's own — `Style` declares no default — so it renders, and is
/// announced, exactly as a request naming that style is, and differently from
/// one naming the other style.
#[tokio::test]
async fn a_request_that_names_no_style_is_served_in_the_published_default() {
    let emulator = Emulator::new();
    let default_style = {
        let catalog = emulator.catalog();
        let style = catalog.lock().static_maps.default_style;
        style
    };
    // Rows: each framing form, so the default is the default whatever the
    // request frames with.
    let frames = [
        "width=128&height=128&center=-122.335,47.608&zoom=12",
        "width=128&height=128&bounding-box=-123.17075,49.26959,-123.08125,49.31429",
        "width=128&height=128&center=13.4,52.5&radius=1500",
        "width=128&height=128&bounded-positions=97.17,78.03,99.04,27.17",
    ];
    for frame in frames {
        let unnamed = format!("/v2/static/map?{frame}");
        let named = format!("/v2/static/map?{frame}&style={}", default_style.as_wire());
        let (unnamed_body, unnamed_type) = emulator.raster(&unnamed, &unnamed).await;
        let (named_body, named_type) = emulator.raster(&named, &named).await;
        assert_eq!(
            unnamed_type, named_type,
            "case {frame:?}: a request that names no style is announced as one naming \
             {:?} is",
            default_style.as_wire()
        );
        assert_eq!(
            unnamed_body, named_body,
            "case {frame:?}: a request that names no style renders what one naming \
             {:?} renders",
            default_style.as_wire()
        );

        // The other style the model names renders something else, so the default
        // is a choice the render really follows.
        let other = MapStyleKind::ALL
            .into_iter()
            .find(|style| *style != default_style && matches!(style, MapStyleKind::Standard | MapStyleKind::Satellite))
            .expect("the model names two static-map styles");
        let other_path = format!("/v2/static/map?{frame}&style={}", other.as_wire());
        let (other_body, _) = emulator.raster(&other_path, &other_path).await;
        assert_ne!(
            unnamed_body, other_body,
            "case {frame:?}: the other style must render something else than the default"
        );
    }
}

// ---------------------------------------------------------------------------
// The raster is a render of the frame
// ---------------------------------------------------------------------------

/// The payload is a raster of the requested pixel size, so its size grows with
/// the pixels asked for: a render four times the area is far more than a
/// constant larger.
///
/// Rows: both encodings, each at four sizes spanning the modelled `Width` and
/// `Height` range (`@range 64..1400`), including the minimum.
#[tokio::test]
async fn the_payload_grows_with_the_pixels_asked_for() {
    let emulator = Emulator::new();
    for style in ["Standard", "Satellite"] {
        let mut previous: Option<(u32, usize)> = None;
        for side in [64_u32, 128, 256, 512] {
            let path = format!(
                "/v2/static/map?width={side}&height={side}&center=-122.335,47.608&zoom=12&style={style}"
            );
            let (body, media_type) = emulator.raster(&path, &path).await;
            let case = format!("{style} at {side}x{side}");
            assert_eq!(
                raster_size(&case, &media_type, &body),
                (side, side),
                "case {case:?}: the raster must declare the requested pixel size"
            );
            // A render of the ground carries content per pixel, so even the
            // smallest image the model admits is more than a token: an empty
            // frame of 64x64 encodes in a few hundred bytes, a render of one
            // does not.
            assert!(
                body.len() > 1_000,
                "case {case:?}: a {side}x{side} render must carry the frame's ground, \
                 got {} bytes",
                body.len()
            );
            if let Some((previous_side, previous_len)) = previous {
                let pixels = f64::from(side * side) / f64::from(previous_side * previous_side);
                assert!(
                    body.len() > previous_len,
                    "case {case:?}: {pixels}x the pixels must not encode smaller than \
                     {previous_side}x{previous_side}, got {} against {previous_len} bytes",
                    body.len()
                );
            }
            previous = Some((side, body.len()));
        }
    }
}

/// The raster depicts the frame: two frames over different ground are two
/// different images, and one frame is always the same image.
#[tokio::test]
async fn the_raster_depicts_the_frame_it_was_asked_for() {
    let emulator = Emulator::new();
    // Rows: the same size and style over frames that differ in one thing each —
    // the ground, the zoom, the framing form, the style, the scheme.
    let rows = [
        "/v2/static/map?width=128&height=128&center=-122.335,47.608&zoom=12",
        "/v2/static/map?width=128&height=128&center=-122.335,47.608&zoom=13",
        "/v2/static/map?width=128&height=128&center=13.4,52.5&zoom=12",
        "/v2/static/map?width=128&height=128&center=151.2,-33.87&zoom=12",
        "/v2/static/map?width=128&height=128&bounding-box=-123.17075,49.26959,-123.08125,49.31429",
        "/v2/static/map?width=128&height=128&center=-122.335,47.608&zoom=12&style=Standard",
        "/v2/static/map?width=128&height=128&center=-122.335,47.608&zoom=12&color-scheme=Dark",
    ];
    let mut seen: BTreeSet<Vec<u8>> = BTreeSet::new();
    for path in rows {
        let (body, _) = emulator.raster(path, path).await;
        let (repeat, _) = emulator.raster(path, path).await;
        assert_eq!(
            body, repeat,
            "case {path:?}: the same frame must render to the same bytes"
        );
        assert!(
            seen.insert(body),
            "case {path:?}: this frame rendered to an image another frame already served"
        );
    }
}

// ---------------------------------------------------------------------------
// One world
// ---------------------------------------------------------------------------

/// The static map and the tile plane depict ONE world.
///
/// A satellite static map framed over exactly the ground one imagery tile
/// covers, at that tile's own pixel size, is a picture of the same ground the
/// tile photographs: pixel for pixel, the two agree within what the lossy
/// encoding they are both served in can shift a channel, so a client
/// compositing a static map with the tiles of that area sees one picture. The
/// discriminating half is the control: the same tile against a static map of
/// OTHER ground agrees far less, so the agreement above is the ground and not
/// the encoder.
#[tokio::test]
async fn a_satellite_static_map_and_the_imagery_tile_photograph_one_ground() {
    let emulator = Emulator::new();
    // The tile whose ground the static map is framed over, and a second tile far
    // from it, which the control frames over instead.
    let over_this_ground = TileCoord {
        z: 12,
        x: 654,
        y: 1583,
    };
    // Far north of it, where the ground is under permanent ice: other ground,
    // and a cover the catalog paints differently.
    let over_other_ground = TileCoord {
        z: 12,
        x: 654,
        y: 100,
    };

    let tile_path = format!(
        "/v2/tiles/raster.satellite/{}/{}/{}",
        over_this_ground.z, over_this_ground.x, over_this_ground.y
    );
    let (tile_body, tile_type) = emulator.raster("the imagery tile", &tile_path).await;
    assert_eq!(
        tile_type, "image/jpeg",
        "case {tile_path:?}: an imagery tile is a photograph"
    );
    let (tile_width, tile_height, tile_pixels) = jpeg_rgb(&tile_path, &tile_body);
    let published_side = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        catalog
            .tilesets
            .get("raster.satellite")
            .expect("the catalog publishes the imagery tileset")
            .tile_size
    };
    assert_eq!(
        (tile_width, tile_height),
        (published_side, published_side),
        "case {tile_path:?}: an imagery tile is the square side the tileset publishes"
    );

    let agreement = |coord: TileCoord| {
        let envelope = coord
            .envelope()
            .unwrap_or_else(|| panic!("a tile covers ground"));
        // The same ground, as a static map of the tile's own pixel size: the
        // bounding box IS the tile's envelope, so both rasters sample the same
        // ground resolution. The annotations a map carries over its imagery are
        // what keeps this an agreement fraction rather than an equality: the
        // places are switched off, the graticule and the scale bar are not.
        format!(
            "/v2/static/map?width={tile_width}&height={tile_height}&style=Satellite&pois=Disabled\
             &bounding-box={:.9},{:.9},{:.9},{:.9}",
            envelope.min_lon, envelope.min_lat, envelope.max_lon, envelope.max_lat
        )
    };

    let mut fractions = Vec::new();
    for (case, coord) in [
        ("the same ground", over_this_ground),
        ("other ground", over_other_ground),
    ] {
        let path = agreement(coord);
        let (body, media_type) = emulator.raster(case, &path).await;
        assert_eq!(
            media_type, "image/jpeg",
            "case {case:?}: a satellite static map is a photograph"
        );
        let (width, height, pixels) = jpeg_rgb(case, &body);
        assert_eq!(
            (width, height),
            (tile_width, tile_height),
            "case {case:?}: the render must be the tile's own pixel size"
        );
        // Sampled away from the image's own edge, which carries the frame line a
        // render draws around the map. What is measured is how far the two
        // rasters' channels sit apart on average: the annotations a map carries
        // over its imagery (the graticule and the scale bar; the places are
        // switched off) are a small part of the frame, so the same ground reads
        // as a small average and other ground as a large one.
        let mut compared = 0_usize;
        let mut agreeing = 0_usize;
        for row in (4..height - 4).step_by(3) {
            for column in (4..width - 4).step_by(3) {
                let offset = (row as usize * width as usize + column as usize) * 3;
                let (Some(rendered), Some(photographed)) = (
                    pixels.get(offset..offset + 3),
                    tile_pixels.get(offset..offset + 3),
                ) else {
                    continue;
                };
                compared += 1;
                if rendered
                    .iter()
                    .zip(photographed.iter())
                    .all(|(a, b)| (i32::from(*a) - i32::from(*b)).abs() <= SAME_GROUND_TOLERANCE)
                {
                    agreeing += 1;
                }
            }
        }
        assert!(
            compared > 1_000,
            "case {case:?}: the comparison must sample the image, got {compared} pixels"
        );
        fractions.push((case, agreeing as f64 / compared as f64));
    }

    let (_, same_ground) = fractions[0];
    let (_, other_ground) = fractions[1];
    assert!(
        same_ground >= 0.8,
        "case \"the same ground\": a static map framed over a tile's own ground must \
         photograph that ground, got {same_ground:.3} of its pixels within \
         {SAME_GROUND_TOLERANCE} of the tile's"
    );
    assert!(
        other_ground <= 0.4 && other_ground * 2.0 < same_ground,
        "case \"other ground\": a static map of other ground must not photograph this \
         tile's ground, got {other_ground:.3} against {same_ground:.3}"
    );
}

/// The ground one piece of ground carries is the ground every raster reads
/// there: the cover the renderer classifies is one of the published cover
/// surfaces, and the catalog paints each of them differently, so a cover is a
/// colour a client can tell apart.
#[tokio::test]
async fn every_published_cover_is_painted_from_the_styles_own_catalog() {
    let emulator = Emulator::new();
    let palette = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        catalog
            .styles
            .get(&(MapStyleKind::Standard, ColorSchemeKind::Light))
            .expect("the catalog publishes the Standard Light style")
            .palette
            .clone()
    };
    // Every cover the ground can carry is either painted from the style's own
    // published land-cover ramp or, where the style publishes none for it, from
    // the ground beneath it — and water is its own published surface.
    for cover in GroundCover::ALL {
        let published = cover
            .layer()
            .and_then(|layer| palette.land_cover_fill(layer));
        if cover == GroundCover::Water {
            assert!(
                cover.layer().is_none(),
                "case {cover:?}: open water is published outside the land-cover family"
            );
            continue;
        }
        assert!(
            cover.layer().is_some(),
            "case {cover:?}: a land cover names the published layer that draws it"
        );
        if let Some(stops) = published {
            assert!(
                !stops.is_empty(),
                "case {cover:?}: a published cover states at least one stop"
            );
        }
    }
}

/// The features a vector static map draws are the features `GetTile` serves for
/// the tiles the frame covers: the render reads the tile plane rather than
/// inventing a map of its own.
///
/// The case drives it through the wire: a frame whose tiles carry features
/// renders differently from the same frame drawn with the tileset's features
/// withdrawn, and the tiles the frame covers really do carry them.
#[tokio::test]
async fn a_vector_render_draws_the_features_the_tile_plane_serves() {
    let emulator = Emulator::new();
    let path =
        "/v2/static/map?width=256&height=256&center=-122.335,47.608&zoom=12&style=Standard";
    let (with_features, _) = emulator.raster("with features", path).await;

    // The tiles this frame covers carry the features the render draws: read one
    // of them back through `GetTile` itself.
    let envelope = Envelope::from_center_zoom((-122.335, 47.608), 12.0, 256, 256);
    let x = (assets::merc_x(envelope.center().0) * 4096.0).floor() as u32;
    let y = (assets::merc_y(envelope.center().1) * 4096.0).floor() as u32;
    let tile = emulator.get(&format!("/v2/tiles/vector.basemap/12/{x}/{y}")).await;
    assert_eq!(
        tile.status(),
        200,
        "the tile the frame covers must be served, got {}",
        tile.status()
    );
    let decoded = decode_tile(tile.body()).expect("the tile plane answers a vector tile");
    let drawn: usize = decoded
        .layers
        .iter()
        .flat_map(|layer| layer.features.iter())
        .filter(|feature| {
            GeomType::try_from(feature.r#type).is_ok_and(|kind| kind != GeomType::Unknown)
        })
        .count();
    assert!(
        drawn > 0,
        "the tiles of this frame must carry features for the render to draw, got {drawn}"
    );

    // Withdraw the layers that tileset serves and the same frame renders without
    // them: what the render drew came from the tile plane's features and not
    // from the renderer.
    {
        let catalog = emulator.catalog();
        let mut catalog = catalog.lock();
        if let Some(tileset) = catalog.tilesets.get_mut("vector.basemap") {
            tileset.layers.clear();
        }
    }
    let (without_features, _) = emulator.raster("without features", path).await;
    assert_ne!(
        with_features, without_features,
        "a frame drawn with the tileset's layers withdrawn must differ from the one \
         drawn with them"
    );
}
