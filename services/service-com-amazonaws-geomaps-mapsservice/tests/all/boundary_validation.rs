// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request whose values break a bound its model
//! declares, and the image a static map is.
//!
//! The rules these cases pin, each over a table of inputs rather than over one
//! recorded request:
//!
//! * **A value outside a modeled constraint is refused** with HTTP 400 and the
//!   modeled `ValidationException`, whose message is member-scoped and terse —
//!   `'<Member>' must <clause>`, with the member spelled as the model spells it
//!   (`Height`, `X`, `AdditionalFeatures[0]`, zero-based), the bound taken from
//!   the model and no request value echoed — and whose `@required` `FieldList`
//!   repeats that sentence under the member it is about. Every class a refusal
//!   is recorded for is a row: a `@length` maximum, a `@range` minimum and
//!   maximum, a scalar `@pattern` and a list element outside its enumerated
//!   shape.
//! * **A value AT a modeled bound is legal**: the edge of each bound is served,
//!   so the refusal above is about crossing the bound and not about nearing it.
//! * **A static map is a raster** of the pixel size the request asked for,
//!   announced as the encoding the requested style is rendered in — which is
//!   the only place a static-map consumer can confirm the size and the format
//!   it got.
//!
//! The suite reuses `map_assets.rs`'s harness (one engine, one router, real
//! HTTP requests); automod compiles both as modules of the one test target, so
//! the helpers are shared rather than copied.

use bytes::Bytes;
use service_com_amazonaws_geomaps_mapsservice::state::ColorSchemeKind;

use crate::map_assets::{
    assert_ok, body_text, decode_jpeg, decode_png, error_code, header, Emulator,
};

/// A `GetTile` address under the basemap tileset, at a zoom the catalog serves.
const TILE: &str = "/v2/tiles/vector.basemap/10/165/360";

/// A `GetStaticMap` address that renders, which each row perturbs by one
/// parameter.
const STATIC_MAP: &str = "/v2/static/map?width=200&height=200&center=-122.335,47.608&zoom=12";

/// A well-formed `longitude,latitude` list of exactly `len` characters.
///
/// The shortest pair is `0,0` and each further pair adds `,0,0`, so the
/// remaining 0..=3 characters are taken up by widening the first pair's
/// coordinates, which the modeled `PositionListString` pattern admits up to
/// three digits of longitude and two of latitude for.
fn position_list(len: usize) -> String {
    assert!(len >= 3, "the shortest position list is three characters");
    let pairs = (len - 3) / 4;
    let (lon, lat) = match (len - 3) % 4 {
        0 => ("0", "0"),
        1 => ("10", "0"),
        2 => ("100", "0"),
        _ => ("100", "10"),
    };
    let mut list = format!("{lon},{lat}");
    for _ in 0..pairs {
        list.push_str(",0,0");
    }
    assert_eq!(
        list.chars().count(),
        len,
        "the generated list must be exactly {len} characters"
    );
    list
}

/// The refusal a response carries: its message and its field list, read off the
/// wire the way a client reads them.
fn refusal(case: &str, response: &http::Response<Bytes>) -> (String, Vec<(String, String)>) {
    let body: serde_json::Value = serde_json::from_slice(response.body()).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: a refusal must carry a JSON body, got {error} in {}",
            body_text(response)
        )
    });
    let message = body
        .get("message")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let field_list = body
        .get("fieldList")
        .and_then(serde_json::Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .map(|field| {
                    (
                        field
                            .get("name")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        field
                            .get("message")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    (message, field_list)
}

/// Every class of modeled constraint a refusal is recorded for, on both
/// operations that model `ValidationException`: the sentence names the member as
/// the model spells it and the bound as the model states it, and the field list
/// repeats it.
#[tokio::test]
async fn a_value_outside_a_modeled_constraint_is_refused_member_scoped() {
    let emulator = Emulator::new();
    // Rows: (request, the message the refusal must state). They differ along
    // what the rule generalises over — the constraint class, the member, the
    // operation, and for a list the position of the offending element.
    let rows: Vec<(String, String)> = vec![
        // @pattern on a scalar: the label is not a decimal number.
        (
            "/v2/tiles/vector.basemap/10/b/360".to_string(),
            "'X' must match regex \\d+".to_string(),
        ),
        (
            "/v2/tiles/vector.basemap/10/165/b".to_string(),
            "'Y' must match regex \\d+".to_string(),
        ),
        (
            "/v2/tiles/vector.basemap/z/165/360".to_string(),
            "'Z' must match regex \\d+".to_string(),
        ),
        (
            "/v2/tiles/bad%20tileset!/0/0/0".to_string(),
            "'Tileset' must match regex ^[-.\\w]+$".to_string(),
        ),
        (
            format!("{STATIC_MAP}&political-view=usa"),
            "'PoliticalView' must match regex ^([A-Z]{2}|[A-Z]{3})$".to_string(),
        ),
        // A tile coordinate that is not an integer. The modeled `\d+` is a
        // Smithy pattern and so holds of any label CONTAINING digits, which
        // leaves the whole-label rule to the operation; the sentence keeps the
        // same member-scoped form.
        (
            "/v2/tiles/vector.basemap/10/2b/360".to_string(),
            "'X' must be an integer.".to_string(),
        ),
        (
            "/v2/tiles/vector.basemap/10/165/36y".to_string(),
            "'Y' must be an integer.".to_string(),
        ),
        (
            "/v2/tiles/vector.basemap/1a/165/360".to_string(),
            "'Z' must be an integer.".to_string(),
        ),
        // @length maxima, on a label, on a path member and on the two
        // query-bound position lists.
        (
            "/v2/tiles/vector.basemap/10/99999999/360".to_string(),
            "'X' must have length at most 7".to_string(),
        ),
        (
            "/v2/tiles/vector.basemap/100/165/360".to_string(),
            "'Z' must have length at most 2".to_string(),
        ),
        (
            format!("/v2/tiles/{}/0/0/0", "t".repeat(101)),
            "'Tileset' must have length at most 100".to_string(),
        ),
        (
            format!("{STATIC_MAP}&bounded-positions={}", position_list(5001)),
            "'BoundedPositions' must have length at most 5000".to_string(),
        ),
        (
            format!("{STATIC_MAP}&bounding-box={}", position_list(101)),
            "'BoundingBox' must have length at most 100".to_string(),
        ),
        // A @length minimum.
        (
            format!("{STATIC_MAP}&lang=e"),
            "'Language' must have length at least 2".to_string(),
        ),
        // @range, both ends, on three members.
        (
            "/v2/static/map?width=200&height=63&center=-122.335,47.608&zoom=12".to_string(),
            "'Height' must not be less than 64".to_string(),
        ),
        (
            "/v2/static/map?width=200&height=1401&center=-122.335,47.608&zoom=12".to_string(),
            "'Height' must not be greater than 1400".to_string(),
        ),
        (
            "/v2/static/map?width=63&height=200&center=-122.335,47.608&zoom=12".to_string(),
            "'Width' must not be less than 64".to_string(),
        ),
        (
            "/v2/static/map?width=2000&height=200&center=-122.335,47.608&zoom=12".to_string(),
            "'Width' must not be greater than 1400".to_string(),
        ),
        (
            "/v2/static/map?width=200&height=200&center=-122.335,47.608&zoom=21".to_string(),
            "'Zoom' must not be greater than 20".to_string(),
        ),
        (
            format!("{STATIC_MAP}&padding=400"),
            "'Padding' must not be greater than 350".to_string(),
        ),
        // An enumerated shape: a scalar member, and a list element at the
        // first and the second position, named ZERO-based.
        (
            format!("{TILE}?additional-features=Contours"),
            "'AdditionalFeatures[0]' must contain an enumerated value from \
             TileAdditionalFeature"
                .to_string(),
        ),
        (
            format!("{TILE}?additional-features=Transit&additional-features=Contours"),
            "'AdditionalFeatures[1]' must contain an enumerated value from \
             TileAdditionalFeature"
                .to_string(),
        ),
        (
            format!("{STATIC_MAP}&style=Nope"),
            "'Style' must contain an enumerated value from StaticMapStyle".to_string(),
        ),
        (
            format!("{STATIC_MAP}&color-scheme=Purple"),
            "'ColorScheme' must contain an enumerated value from ColorScheme".to_string(),
        ),
        (
            format!("{STATIC_MAP}&pois=Nope"),
            "'PointsOfInterests' must contain an enumerated value from MapFeatureMode".to_string(),
        ),
        (
            format!("{STATIC_MAP}&label-size=Huge"),
            "'LabelSize' must contain an enumerated value from LabelSize".to_string(),
        ),
        (
            format!("{STATIC_MAP}&scale-unit=Furlongs"),
            "'ScaleBarUnit' must contain an enumerated value from ScaleBarUnit".to_string(),
        ),
    ];

    for (path, expected) in rows {
        let case = expected.clone();
        let response = emulator.get(&path).await;
        assert_eq!(
            response.status(),
            400,
            "case {case:?}: expected 400 for {path:?}, got {} with body {}",
            response.status(),
            body_text(&response)
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: a broken bound is the modeled ValidationException, got {:?}",
            error_code(&response)
        );
        let (message, field_list) = refusal(&case, &response);
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );
        let member = expected
            .trim_start_matches('\'')
            .split('\'')
            .next()
            .expect("the sentence names its member first")
            .to_string();
        assert_eq!(
            field_list,
            vec![(member.clone(), expected.clone())],
            "case {case:?}: the field list must be one entry naming {member:?}, got \
             {field_list:?}"
        );
        // A `@sensitive` member's value is never echoed: no refusal above names
        // a value the request sent.
        for echoed in ["99999999", "Contours", "Purple", "1401", "2000", "2b", "36y"] {
            assert!(
                !message.contains(echoed),
                "case {case:?}: the refusal must not echo the request value {echoed:?}, \
                 got {message:?}"
            );
        }
    }
}

/// The other side of the rule: a value AT a modeled bound is legal, so the
/// refusals above are about crossing a bound rather than reaching it.
#[tokio::test]
async fn a_value_at_a_modeled_bound_is_served() {
    let emulator = Emulator::new();
    // Rows: the edge of each bound the cases above cross.
    let rows: Vec<String> = vec![
        // `X` and `Z` at their @length maxima, addressing a tile that exists.
        "/v2/tiles/vector.basemap/10/0000000/360".to_string(),
        "/v2/tiles/vector.basemap/10/165/360".to_string(),
        // `BoundedPositions` at exactly its 5000-character maximum. It frames
        // the image itself, so it names neither centre nor zoom.
        format!(
            "/v2/static/map?width=200&height=200&bounded-positions={}",
            position_list(5000)
        ),
        // Each @range bound's own edge.
        "/v2/static/map?width=64&height=64&center=-122.335,47.608&zoom=12".to_string(),
        "/v2/static/map?width=200&height=1400&center=-122.335,47.608&zoom=12".to_string(),
        "/v2/static/map?width=200&height=200&center=-122.335,47.608&zoom=20".to_string(),
        // The modeled range admits a zoom of 0, but the service's own lower
        // bound is exclusive of it (a zoom of 0 frames no area to draw), so the
        // smallest zoom SERVED is the first one above it — see
        // `refusal_envelope.rs` for the refusal of 0 itself.
        "/v2/static/map?width=200&height=200&center=-122.335,47.608&zoom=0.1".to_string(),
        // `Language` at its two-character minimum, and `PoliticalView` at both
        // lengths its pattern admits.
        format!("{STATIC_MAP}&lang=en"),
        format!("{STATIC_MAP}&political-view=AR"),
        format!("{STATIC_MAP}&political-view=ARG"),
        // Every value of each enumerated member.
        format!("{TILE}?additional-features=ContourLines&additional-features=Transit"),
        format!("{STATIC_MAP}&style=Satellite&color-scheme=Dark&pois=Disabled&label-size=Large&scale-unit=MilesKilometers"),
    ];
    for path in rows {
        let response = emulator.get(&path).await;
        assert_ok(&path, &response);
    }

    // A tileset name at its 100-character maximum is a legal name: it is
    // refused for naming no tileset, not for its length — and `Tileset` is a
    // closed set this service publishes, so an unlisted name is a field that
    // cannot be satisfied rather than a resource that might appear later.
    let path = format!("/v2/tiles/{}/0/0/0", "t".repeat(100));
    let response = emulator.get(&path).await;
    assert_eq!(
        response.status(),
        400,
        "case {path:?}: a name at the modeled maximum is legal, so the refusal is about \
         the tileset not being one of the published set, got {} with body {}",
        response.status(),
        body_text(&response)
    );
    assert_eq!(
        error_code(&response),
        "ValidationException",
        "case {path:?}: expected ValidationException, got {:?}",
        error_code(&response)
    );
}

/// The eight bytes every PNG opens with
/// (<https://www.w3.org/TR/png/#5PNG-file-signature>).
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// The start-of-image marker every JPEG document opens with (ITU-T T.81 B.1).
const JPEG_SIGNATURE: [u8; 2] = [0xff, 0xd8];

/// A static map is a raster whose frame header carries the pixel size the
/// request asked for, in the encoding its style is rendered in.
#[tokio::test]
async fn a_static_map_is_a_raster_of_the_requested_size() {
    let emulator = Emulator::new();
    // The media type a request that names no style is served under: the
    // encoding of the style the catalog publishes as this operation's own.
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
    // Rows: the two file names (so both pixel ratios), each framing form, the
    // smallest size the model admits, and each style `StaticMapStyle` names —
    // the size is the request's in every row, and the encoding the style's.
    let rows = [
        (
            "/v2/static/map?width=320&height=240&center=-122.335,47.608&zoom=12",
            320,
            240,
            default_media_type,
        ),
        (
            "/v2/static/map@2x?width=320&height=240&center=-122.335,47.608&zoom=12",
            640,
            480,
            default_media_type,
        ),
        (
            "/v2/static/map?width=64&height=64&center=13.4,52.5&radius=1500",
            64,
            64,
            default_media_type,
        ),
        (
            "/v2/static/map?width=256&height=128&bounding-box=-123.17075,49.26959,-123.08125,49.31429",
            256,
            128,
            default_media_type,
        ),
        (
            "/v2/static/map?width=320&height=240&center=-122.335,47.608&zoom=12&style=Standard",
            320,
            240,
            "image/png",
        ),
        (
            "/v2/static/map?width=320&height=240&center=-122.335,47.608&zoom=12&style=Satellite",
            320,
            240,
            "image/jpeg",
        ),
        (
            "/v2/static/map@2x?width=320&height=240&center=-122.335,47.608&zoom=12&style=Satellite",
            640,
            480,
            "image/jpeg",
        ),
    ];
    for (path, width, height, media_type) in rows {
        let response = emulator.get(path).await;
        assert_ok(path, &response);
        assert_eq!(
            header(&response, "content-type"),
            media_type,
            "case {path:?}: a static map is announced as the encoding its style renders in, got {:?}",
            header(&response, "content-type")
        );
        let body = response.body();
        let (decoded_width, decoded_height) = if media_type == "image/jpeg" {
            assert_eq!(
                body.get(..JPEG_SIGNATURE.len()),
                Some(&JPEG_SIGNATURE[..]),
                "case {path:?}: the body must open with the JPEG start-of-image marker, got {:?}",
                body.get(..JPEG_SIGNATURE.len())
            );
            let (w, h, _) = decode_jpeg(path, body);
            (w, h)
        } else {
            assert_eq!(
                body.get(..PNG_SIGNATURE.len()),
                Some(&PNG_SIGNATURE[..]),
                "case {path:?}: the body must open with the PNG signature, got {:?}",
                body.get(..PNG_SIGNATURE.len())
            );
            let (w, h, _) = decode_png(path, body);
            (w, h)
        };
        assert_eq!(
            (decoded_width, decoded_height),
            (width, height),
            "case {path:?}: the frame header must state the requested pixel size, got {decoded_width}x{decoded_height}"
        );
    }
}
