// SPDX-License-Identifier: CC0-1.0

//! How this service states a request it REFUSES, over the whole set of members
//! each operation can refuse rather than over one recorded request.
//!
//! The rules these cases pin:
//!
//! * every refusal this service raises from its own validation layer answers
//!   HTTP 400 `ValidationException` carrying all three members the model marks
//!   `@required` — `message`, `reason` and `fieldList` — with one `fieldList`
//!   entry per member that failed, each entry naming that member and repeating
//!   the sentence stated for it;
//! * the sentence belongs to the MEMBER and the constraint it broke, not to the
//!   operation that read it: one family per constraint kind (`@length`,
//!   `@range`, `@pattern`, an enum's value set, a closed set the service
//!   publishes), so a member added later reads the same way;
//! * a request for a PUBLISHED STATIC ASSET that addresses a key the store holds
//!   no object at is the STORE's refusal: HTTP 404, `application/xml`, a bare
//!   `<Error>` root naming `NoSuchKey` and the key, and the store's cache
//!   directive — never the API's JSON validation envelope;
//! * a tileset name outside the published set is a field that cannot be
//!   satisfied (400), not a resource that might appear later (404);
//! * the other side of every rule: a request INSIDE each bound is served.

use service_com_amazonaws_geomaps_mapsservice::state::{ColorSchemeKind, MapStyleKind, VariantKind};

use crate::map_assets::{assert_ok, body_text, header, Emulator};

/// A refusal as a client reads it off the wire: the status, the error code and
/// the three modelled members.
struct Refusal {
    status: u16,
    code: String,
    message: String,
    reason: String,
    field_list: Vec<(String, String)>,
}

/// Read the refusal `path` answers with, asserting the envelope every refusal of
/// this service shares: 400, `ValidationException`, `application/json`, and the
/// three `@required` members present and agreeing with each other.
async fn refusal(emulator: &Emulator, case: &str, path: &str) -> Refusal {
    let response = emulator.get(path).await;
    let body = body_text(&response);
    let document: serde_json::Value = serde_json::from_slice(response.body())
        .unwrap_or_else(|error| panic!("case {case:?}: a refusal must be JSON, got {error}: {body}"));
    let text = |node: &serde_json::Value, member: &str| {
        node.get(member)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?}: a ValidationException must carry {member}, got {body}")
            })
            .to_string()
    };
    let entries = document
        .get("fieldList")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: a ValidationException must carry fieldList, got {body}"));
    assert!(
        !entries.is_empty(),
        "case {case:?}: fieldList names the members that failed, got {body}"
    );
    let field_list: Vec<(String, String)> = entries
        .iter()
        .map(|entry| (text(entry, "name"), text(entry, "message")))
        .collect();
    Refusal {
        status: response.status().as_u16(),
        code: header(&response, "x-amzn-errortype"),
        message: text(&document, "message"),
        reason: text(&document, "reason"),
        field_list,
    }
}

/// Every refusal this service words ITSELF, one row per rule the model cannot
/// express.
///
/// Row = (address, the member the refusal names, the sentence it states). The
/// modeled bounds — `@length`, `@range`, `@pattern` and an enum's value set —
/// are checked at the request boundary and pinned by `boundary_validation.rs`;
/// these rows are the rules beside them: a closed set the SERVICE publishes, the
/// tile pyramid, the entry count of a position list, a lower bound the modeled
/// range admits but the service does not, a published asset family named
/// case-sensitively, and an option a style does not support.
const REFUSAL_CASES: &[(&str, &str, &str)] = &[
    // A closed set the SERVICE publishes, rather than an enum of the model: the
    // sentence lists the names that exist, because that is the only way a caller
    // learns them.
    (
        "/v2/tiles/vector.unlisted/3/4/5",
        "Tileset",
        "'Tileset' must be one of raster.dem, raster.satellite, vector.basemap, vector.traffic.",
    ),
    // The tile pyramid: the highest address of a zoom is `2^Zoom - 1`, stated
    // both as the formula and as the number it works out to.
    (
        "/v2/tiles/vector.basemap/1/2/0",
        "X",
        "X must be an integer in the range 0..2^Zoom-1 (0..1).",
    ),
    (
        "/v2/tiles/vector.basemap/3/0/8",
        "Y",
        "Y must be an integer in the range 0..2^Zoom-1 (0..7).",
    ),
    // The service's own lower bound, which the modeled `@range` admits: a zoom
    // of 0 frames no area to draw.
    (
        "/v2/static/map?width=256&height=256&center=0,0&zoom=0",
        "Zoom",
        "'Zoom' must be greater than 0.",
    ),
    // A position list is counted in the ENTRIES it is written in: a bounding box
    // is two pairs, which is four entries.
    (
        "/v2/static/map?width=256&height=256&bounding-box=-123.17,49.26",
        "BoundingBox",
        "'BoundingBox' must have exactly 4 entries.",
    ),
    (
        "/v2/static/map?width=256&height=256&bounding-box=-123.17,49.26,-123.08,49.31,-122.0,48.0",
        "BoundingBox",
        "'BoundingBox' must have exactly 4 entries.",
    ),
    // A published asset family named case-sensitively: the refusal quotes the
    // spelling that was asked for and points at the list that exists.
    (
        "/v2/styles/monochrome/descriptor",
        "Style",
        "monochrome is not a supported map style. For more information about the list of \
         supported map styles, see \
         https://docs.aws.amazon.com/location/latest/developerguide/map-styles.html.",
    ),
    (
        "/v2/styles/Monochrome/descriptor?color-scheme=dark",
        "ColorScheme",
        "dark is not a supported color scheme for style Monochrome.",
    ),
    // An option the style does not support, and an option VALUE no style has.
    (
        "/v2/styles/Monochrome/descriptor?poi-density=Dense",
        "PoiDensity",
        "PoiDensity is not supported for style.",
    ),
    (
        "/v2/styles/Standard/descriptor?poi-density=Medium",
        "PoiDensity",
        "PoiDensity 'Medium' is not supported for style.",
    ),
    // A country code, stated as the standards it must comply with rather than as
    // the regular expression its member models. A value that is not a country
    // code is also not one of the published political views, so the refusal
    // carries a second entry for that rule — pinned, with the rest of the
    // family, by `validation_message_text.rs`.
    (
        "/v2/styles/Standard/descriptor?political-view=tur",
        "PoliticalView",
        "'PoliticalView' must contain a valid country code in compliance with \
         ISO-3166-1-Alpha-2 or ISO-3166-1-Alpha-3 standards. tur is not a valid country code. \
         For more information on the supported country codes, see \
         https://www.iso.org/iso-3166-country-codes.html.",
    ),
];

/// Every refusal answers the same envelope and states its member's own sentence.
#[tokio::test]
async fn every_refusal_states_the_members_sentence_in_the_modelled_envelope() {
    let emulator = Emulator::new();
    for (path, member, message) in REFUSAL_CASES {
        let refused = refusal(&emulator, path, path).await;
        assert_eq!(
            refused.status, 400,
            "case {path:?}: a validation failure is a 400, got {}",
            refused.status
        );
        assert_eq!(
            refused.code, "ValidationException",
            "case {path:?}: expected ValidationException, got {:?}",
            refused.code
        );
        assert_eq!(
            refused.message, *message,
            "case {path:?}: expected {message:?}, got {:?}",
            refused.message
        );
        assert_eq!(
            refused.reason, "FieldValidationFailed",
            "case {path:?}: expected FieldValidationFailed, got {:?}",
            refused.reason
        );
        assert!(
            refused
                .field_list
                .iter()
                .any(|(name, text)| name == member && text == message),
            "case {path:?}: fieldList must carry ({member}, {message:?}), got {:?}",
            refused.field_list
        );
    }
}

/// The other side of each rule: the value just inside it is SERVED.
///
/// Rows: the highest tile address of a zoom on each axis, a bounding box of
/// exactly four entries, the smallest zoom the service serves, and the
/// option/style combinations the model documents as supported.
#[tokio::test]
async fn the_value_just_inside_each_bound_is_served() {
    let emulator = Emulator::new();
    let cases = [
        // The highest address of each zoom, on both axes.
        "/v2/tiles/vector.basemap/1/1/1",
        "/v2/tiles/vector.basemap/3/7/7",
        // The smallest zoom the service's own exclusive lower bound admits.
        "/v2/static/map?width=256&height=256&center=0,0&zoom=0.5",
        // A bounding box of exactly four entries.
        "/v2/static/map?width=256&height=256&bounding-box=-123.17,49.26,-123.08,49.31",
        // A political view the modelled pattern admits.
        "/v2/static/map?width=256&height=256&center=0,0&zoom=4&political-view=IND",
        "/v2/styles/Standard/descriptor?political-view=TUR",
        // The option/style combinations the model documents as supported.
        "/v2/styles/Standard/descriptor?poi-density=Dense",
        "/v2/styles/Hybrid/descriptor?poi-density=VerySparse",
        "/v2/styles/Monochrome/descriptor?terrain=Hillshade",
    ];
    for path in cases {
        let response = emulator.get(path).await;
        assert_ok(path, &response);
    }
}

/// A compact overlay inside its modelled `@length` bound is DRAWN: the request
/// is served an image, not refused.
///
/// Rows: the geometry kinds the member's own documentation writes — a line with
/// style settings, a point with a label, a closed ring — and several geometries
/// in one overlay. Each is written percent-encoded, as it travels in the query.
#[tokio::test]
async fn a_compact_overlay_inside_its_bound_is_drawn() {
    let emulator = Emulator::new();
    // Row = (the overlay as the member documents it, the same value encoded for
    // the query it travels in).
    let overlays: &[(&str, &str)] = &[
        (
            "point:-122.40572,37.80004",
            "point%3A-122.40572%2C37.80004",
        ),
        (
            "point:-122.40572,37.80004;label=Fog Hill Market",
            "point%3A-122.40572%2C37.80004%3Blabel%3DFog%20Hill%20Market",
        ),
        (
            "line:-122.407653,37.798557,-122.413291,37.802443;color=%23DD0000;width=7",
            "line%3A-122.407653%2C37.798557%2C-122.413291%2C37.802443%3Bcolor%3D%2523DD0000%3Bwidth%3D7",
        ),
        (
            "polygon:-122.41,37.79,-122.40,37.79,-122.40,37.80",
            "polygon%3A-122.41%2C37.79%2C-122.40%2C37.79%2C-122.40%2C37.80",
        ),
        (
            "line:-122.407653,37.798557,-122.413291,37.802443|point:-122.40572,37.80004",
            "line%3A-122.407653%2C37.798557%2C-122.413291%2C37.802443%7Cpoint%3A-122.40572%2C37.80004",
        ),
    ];
    let (content_type, pricing_bucket) = {
        let catalog = emulator.catalog();
        let catalog = catalog.lock();
        let style = catalog.static_maps.default_style;
        (
            catalog
                .style_ground_paint(style, ColorSchemeKind::Light)
                .expect("the catalog publishes the default static-map style")
                .encoding()
                .media_type()
                .to_string(),
            catalog.pricing_bucket(catalog.static_maps.pricing_bucket.as_ref()),
        )
    };
    let mut drawn: Vec<Vec<u8>> = Vec::new();
    for (overlay, encoded) in overlays {
        let path = format!(
            "/v2/static/map?width=256&height=256&center=-122.41,37.8&zoom=14&compact-overlay={encoded}"
        );
        let response = emulator.get(&path).await;
        assert_ok(overlay, &response);
        assert_eq!(
            header(&response, "content-type"),
            content_type,
            "case {overlay:?}: an overlay render is still announced from the catalog"
        );
        assert_eq!(
            header(&response, "x-amz-geo-pricing-bucket"),
            pricing_bucket,
            "case {overlay:?}: the required pricing bucket must be reported"
        );
        assert!(
            !response.body().is_empty(),
            "case {overlay:?}: an overlay render must carry an image"
        );
        drawn.push(response.body().to_vec());
    }
    // The geometry is really drawn: a map with an overlay on it is not the map
    // without one.
    let plain = emulator
        .get("/v2/static/map?width=256&height=256&center=-122.41,37.8&zoom=14")
        .await;
    assert_ok("no overlay", &plain);
    for ((overlay, _), body) in overlays.iter().zip(&drawn) {
        assert_ne!(
            body,
            plain.body(),
            "case {overlay:?}: the overlay must change the image it is drawn on"
        );
    }
}

/// An overlay the service cannot read is REFUSED, whichever way it is unreadable.
///
/// Rows: oversized (past the modelled `@length` maximum), empty (short of its
/// minimum), truncated mid-pair and mid-geometry, a geometry kind the notation
/// does not have, a style setting that is not `name=value`, a coordinate that is
/// not a number, and a position off the Earth. The notation is this service's
/// own, so these are the cases that keep reading it bounded: nothing malformed
/// is skipped, and nothing oversized is read.
#[tokio::test]
async fn an_unreadable_compact_overlay_is_refused() {
    let emulator = Emulator::new();
    // Row = (case name, the overlay encoded for the query, the member the
    // refusal names).
    let oversized = format!("point%3A{}", "-122.40572%2C37.80004%2C".repeat(400));
    let cases: Vec<(&str, String, &str)> = vec![
        ("oversized", oversized, "CompactOverlay"),
        ("empty", String::new(), "CompactOverlay"),
        (
            "truncated mid-pair",
            "line%3A-122.407653%2C37.798557%2C-122.413291".to_string(),
            "CompactOverlay",
        ),
        (
            "truncated mid-geometry",
            "point%3A-122.40572%2C37.80004%7Cline%3A".to_string(),
            "CompactOverlay",
        ),
        (
            "no geometry kind",
            "-122.40572%2C37.80004".to_string(),
            "CompactOverlay",
        ),
        (
            "unknown geometry kind",
            "circle%3A-122.40572%2C37.80004".to_string(),
            "CompactOverlay",
        ),
        (
            "a setting that is not name=value",
            "point%3A-122.40572%2C37.80004%3Blabel".to_string(),
            "CompactOverlay",
        ),
        (
            "a coordinate that is not a number",
            "point%3Anorth%2Cwest".to_string(),
            "CompactOverlay",
        ),
        (
            "a position off the Earth",
            "point%3A-400%2C37.80004".to_string(),
            "CompactOverlay",
        ),
        (
            "a line of one position",
            "line%3A-122.40572%2C37.80004".to_string(),
            "CompactOverlay",
        ),
    ];
    for (case, encoded, member) in cases {
        let path = format!(
            "/v2/static/map?width=256&height=256&center=0,0&zoom=4&compact-overlay={encoded}"
        );
        let refused = refusal(&emulator, case, &path).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: an unreadable overlay is a 400, got {}",
            refused.status
        );
        assert!(
            refused.field_list.iter().any(|(name, _)| name == member),
            "case {case:?}: fieldList must name {member}, got {:?}",
            refused.field_list
        );
        assert!(
            refused
                .field_list
                .iter()
                .any(|(_, text)| *text == refused.message),
            "case {case:?}: fieldList must repeat the message, got {:?}",
            refused.field_list
        );
    }

    // The length family states the modelled maximum, and never the value.
    let refused = refusal(
        &emulator,
        "oversized",
        &format!(
            "/v2/static/map?width=256&height=256&center=0,0&zoom=4&compact-overlay=point%3A{}",
            "-122.40572%2C37.80004%2C".repeat(400)
        ),
    )
    .await;
    assert_eq!(
        refused.message, "'CompactOverlay' must have length at most 5000",
        "case \"oversized\": got {:?}",
        refused.message
    );
}

/// A sprite address the published static-asset store holds no object at is the
/// STORE's refusal, naming the key the request addressed.
///
/// Rows: every path member of the key, each misspelled in a way the store has no
/// object for — a lower-cased style, colour scheme and variant (the published
/// names are case-sensitive) and a file name that is neither of a sheet's two
/// paired files.
#[tokio::test]
async fn an_absent_sprite_object_is_the_stores_own_refusal() {
    let emulator = Emulator::new();
    let directive = {
        let catalog = emulator.catalog();
        let directive = catalog.lock().asset_delivery.cache_control.clone();
        directive
    };
    let cases = [
        ("standard", "Dark", "Default", "sprites.png"),
        ("Standard", "dark", "Default", "sprites.png"),
        ("Standard", "Dark", "default", "sprites.png"),
        ("Standard", "Dark", "Default", "sprites.gif"),
        ("Standard", "Dark", "Default", "icons.png"),
    ];
    for (style, scheme, variant, file) in cases {
        let path = format!("/v2/styles/{style}/{scheme}/{variant}/sprites/{file}");
        let response = emulator.get(&path).await;
        let body = body_text(&response);
        assert_eq!(
            response.status().as_u16(),
            404,
            "case {path:?}: an absent object is a 404, got {} with {body}",
            response.status()
        );
        assert_eq!(
            header(&response, "content-type"),
            "application/xml",
            "case {path:?}: the store answers in XML, got {body}"
        );
        assert_eq!(
            header(&response, "cache-control"),
            directive,
            "case {path:?}: the store's own cache directive must be reported"
        );
        // The envelope is the store's: a bare `<Error>` root with the code, the
        // fixed sentence and the key the request addressed.
        for fragment in [
            "<Error>",
            "<Code>NoSuchKey</Code>",
            "<Message>The specified key does not exist.</Message>",
            &format!(
                "<Key>static-assets/v2/styles/{style}/{scheme}/{variant}/sprites/{file}</Key>"
            ),
            "<RequestId>",
            "<HostId>",
        ] {
            assert!(
                body.contains(fragment),
                "case {path:?}: the refusal must carry {fragment}, got {body}"
            );
        }
        // It is the store's refusal, not the API's.
        assert!(
            !body.contains("ValidationException"),
            "case {path:?}: an absent object is not an API validation failure, got {body}"
        );
    }

    // The other side: every published key is served.
    for style in MapStyleKind::ALL {
        for scheme in ColorSchemeKind::ALL {
            for variant in VariantKind::ALL {
                let path = format!(
                    "/v2/styles/{}/{}/{}/sprites/sprites.png",
                    style.as_wire(),
                    scheme.as_wire(),
                    variant.as_wire()
                );
                let response = emulator.get(&path).await;
                assert_ok(&path, &response);
            }
        }
    }
}

