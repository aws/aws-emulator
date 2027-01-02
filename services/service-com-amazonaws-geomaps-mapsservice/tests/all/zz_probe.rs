// SPDX-License-Identifier: CC0-1.0

//! The one world the raster planes share.
//!
//! Every raster this service serves over a piece of ground — the imagery tiles
//! `GetTile` answers with and the static map `GetStaticMap` renders — is painted
//! from one ground field
//! (`service_com_amazonaws_geomaps_mapsservice::state::ground`). These cases pin
//! that the bytes on the wire really are that field: an imagery tile, decoded,
//! carries at each pixel the colour the field reports for the ground that pixel
//! covers, so a client compositing a tile with a static map of the same area
//! sees one picture rather than two unrelated ones.

use std::sync::Arc;

use bytes::Bytes;
use service_com_amazonaws_geomaps_mapsservice::state::assets::TileCoord;
use service_com_amazonaws_geomaps_mapsservice::state::ground;
use service_com_amazonaws_geomaps_mapsservice::{
    ComAmazonawsGeomapsMapsserviceState, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host a `geo-maps` client addresses.
const HOST: &str = "geo-maps.us-east-1.amazonaws.com";

/// The imagery tileset the styles that read photography declare.
const IMAGERY_TILESET: &str = "raster.satellite";

/// How far a decoded JPEG channel may sit from the colour the ground field
/// reports: baseline JPEG is lossy, so the comparison is of the picture and not
/// of the exact bytes.
const JPEG_CHANNEL_TOLERANCE: i32 = 24;

/// An imagery tile carries, pixel by pixel, the ground the field reports there.
///
/// Rows: tiles at several zooms and in both hemispheres, each sampled at pixels
/// away from the tile's own edge (which carries the seam line a tile is drawn
/// with).
#[tokio::test]
async fn an_imagery_tile_photographs_the_ground_field() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    let palette = {
        let catalog = engine.state::<ComAmazonawsGeomapsMapsserviceState>();
        let catalog = catalog.lock();
        catalog
            .tilesets
            .get(IMAGERY_TILESET)
            .unwrap_or_else(|| panic!("the catalog must publish {IMAGERY_TILESET}"))
            .palette
            .clone()
    };

    for (z, x, y) in [(2_u32, 1_u32, 1_u32), (6, 20, 24), (10, 165, 360), (12, 654, 1583)] {
        let case = format!("{IMAGERY_TILESET} {z}/{x}/{y}");
        let request = http::Request::builder()
            .method(http::Method::GET)
            .uri(format!("https://{HOST}/v2/tiles/{IMAGERY_TILESET}/{z}/{x}/{y}"))
            .header(http::header::HOST, HOST)
            .body(Bytes::new())
            .expect("a well-formed test request");
        let response = router.dispatch(request).await;
        assert_eq!(
            response.status(),
            200,
            "case {case:?}: expected 200, got {} with body {}",
            response.status(),
            String::from_utf8_lossy(response.body())
        );

        let mut decoder = zune_jpeg::JpegDecoder::new(response.body().as_ref());
        let pixels = decoder
            .decode()
            .unwrap_or_else(|error| panic!("case {case:?}: an imagery tile must be a JPEG: {error}"));
        let info = decoder
            .info()
            .unwrap_or_else(|| panic!("case {case:?}: a decoded JPEG states its dimensions"));
        let width = u32::from(info.width);
        let coord = TileCoord { z, x, y };
        // The ground resolution this tile is photographed at: one turn of
        // longitude over the tiles of its zoom, across the tile's own pixels.
        let degrees_per_pixel = 360.0 / (f64::from(width) * TileCoord::axis_tiles(z) as f64);

        for (column, row) in [(17_u32, 23_u32), (128, 64), (200, 199)] {
            let expected = {
                // The pixel's own ground, read the way the renderer reads it:
                // the centre of the cell that pixel covers, on the grid this
                // tileset publishes its tiles at.
                let (lon, lat) = coord.pixel_center_on(width, column, row);
                ground::imagery_rgba(&palette, lon, lat, f64::from(z), degrees_per_pixel)
            };
            let offset = (row as usize * width as usize + column as usize) * 3;
            let actual = pixels
                .get(offset..offset + 3)
                .unwrap_or_else(|| panic!("case {case:?}: pixel {column},{row} must be decoded"));
            for (channel, (served, ground_truth)) in
                actual.iter().zip(expected.iter()).enumerate()
            {
                let difference = i32::from(*served) - i32::from(*ground_truth);
                assert!(
                    difference.abs() <= JPEG_CHANNEL_TOLERANCE,
                    "case {case:?}: pixel {column},{row} channel {channel} must photograph the \
                     ground the field reports, expected about {ground_truth}, got {served}"
                );
            }
        }
    }
}
