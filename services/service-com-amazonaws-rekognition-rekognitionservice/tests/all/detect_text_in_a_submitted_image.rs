// SPDX-License-Identifier: CC0-1.0

//! The TEXT of a submitted image, end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: RekognitionService.DetectText`), dispatched through the same
//! [`MultiServiceRouter`] the production emulator mounts, with the emulator's own Amazon S3
//! mounted beside this service on ONE engine so an image can be submitted either way.
//!
//! THE RULE UNDER TEST: `DetectText` READS the one image the request submits — under the
//! content ceiling, the formats and the dimensions AWS publishes for the general image
//! surface — and answers an image outside any of them with the modelled error for the
//! condition it is outside, while an image it CAN read is answered with the array of text
//! detected in it, beside the version of the detector that read it. What it reads a word off
//! is a text-detection model's reading, which no model of this process makes, so a read image
//! reports the EMPTY array — and still the `TextModelVersion`: "the model version used to
//! detect text" (`smithy_query(query="operation",operation="DetectText")`) names the detector
//! this service deploys, not what that detector found, so it is the same string for every
//! image and is never absent from an answer about one. The request's own `Filters` are settled BEFORE the image is
//! resolved: a region of interest is a RECTANGLE ("uses a `BoundingBox` object to set the
//! region of the image", `smithy_query(query="shape",shape="DetectTextFilters")`), so a region
//! stated by a polygon or stating no box at all is refused as the parameter it is, with the
//! same wording the stored-video text analysis refuses it with and this operation's own name
//! in it.
//!
//! The tables span what the rule generalises over: the FORMAT of the image (PNG, JPEG, bytes
//! that are no image, a PNG the decoder cannot finish), how it was SUBMITTED (inline, as an
//! object of the store, as neither, as both), its SIZE (a few hundred bytes, over a megabyte,
//! one byte past the model's own constraint on the inline member), its DIMENSIONS (one pixel
//! on a side, far inside the maximum, exactly at it, one pixel past it on either side), and
//! the `Filters` it carries (none, an empty region list, one box, as many boxes as the model
//! admits, a word filter at each end of its range, a polygon, a region stating no box).
//!
//! Nothing here depends on the clock: this operation answers what it read at the instant it
//! was asked.

use image::{GrayImage, ImageFormat, Luma};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The router harness with the object store mounted, the dispatch helper, the reduced reply,
// the drawn portrait and its encoder come from the suites that already own them rather than
// being built a second time here.
use crate::face_collections::{bytes_image, call, Reply};
use crate::face_detection::{encode, harness_with_object_store, s3, Portrait, BUCKET};

/// The operation under test.
const OPERATION: &str = "DetectText";

/// The version every answer of this service's text detector names in `TextModelVersion`
/// ("the model version used to detect text",
/// `smithy_query(query="doc",shape="DetectTextResponse",member="TextModelVersion")`): a dotted
/// version string, stated here independently of the implementation so a change to the value
/// shows up as a failure of this suite rather than passing unnoticed.
const TEXT_MODEL_VERSION: &str = "3.0";

/// The largest a side of an image the general image surface analyses may measure, in pixels:
/// Rekognition's documented maximum image dimension, which bounds each side on its own.
const MAX_DIMENSION: u32 = 10_000;

/// The largest inline image the MODEL admits, which is the length constraint on `ImageBlob`
/// (`smithy_query(query="shape",shape="ImageBlob")`: `blob, length 1..5242880`). Content past
/// it never reaches the handler: the boundary refuses the request for the member it violated.
const IMAGE_BLOB_MAX: usize = 5_242_880;

/// The wording each refusal class carries. Fixed text for the class: none of the three
/// interpolates anything from the request.
const INVALID_IMAGE_FORMAT_MESSAGE: &str = "Request has invalid image format";
const MISSING_CONTENT_MESSAGE: &str = "Requested image should either contain bytes or s3 object.";
const CONFLICTING_CONTENT_MESSAGE: &str = "Cannot provide both S3 Location and Image Bytes.";

/// The wording an S3 object this emulator cannot read is refused with.
const UNREADABLE_OBJECT_MESSAGE: &str =
    "Unable to get object metadata from S3. Check object key, region and/or access permissions.";

/// The sentence a region of interest stated by a POLYGON is refused with, naming the API that
/// does not support one: this operation, and nothing from the request.
fn polygon_unsupported_message(api: &str) -> String {
    format!(
        "The {api} API does not support polygons as a region of interest, only rectangles are \
         currently supported"
    )
}

/// The sentence a region of interest that states NO bounding box is refused with.
const MISSING_BOUNDING_BOX_MESSAGE: &str =
    "Region of Interest cannot contain null as value for Bounding Box.";

/// The most regions a request may name: `RegionsOfInterest` is `length 0..10`
/// (`smithy_query(query="shape",shape="DetectTextFilters")`).
const MAX_REGIONS_OF_INTEREST: usize = 10;

/// The keys this suite stages its images under.
const STAGED_PNG: &str = "text/readable.png";
const STAGED_JPEG: &str = "text/readable.jpg";

/// A readable PNG of exactly `width` by `height` pixels, with no face drawn on it.
fn png(width: u32, height: u32) -> Vec<u8> {
    Portrait::blank(width, height, 120).png()
}

/// A readable image of over a megabyte: a square of PSEUDO-RANDOM tones, which compresses to
/// about one byte a pixel, so the submitted image is well inside the model's own constraint on
/// the inline member while being far larger than every other image of this suite.
fn megabyte_png() -> Vec<u8> {
    let side = 1_200u32;
    let mut noise = GrayImage::new(side, side);
    // A three-line xorshift, seeded once, so the image is the same on every run: the suite
    // pulls in no generator for a picture whose only property under test is its SIZE.
    let mut state = 0x2545_f491_4f6c_dd1du64;
    for pixel in noise.pixels_mut() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        *pixel = Luma([(state >> 24) as u8]);
    }
    let encoded = encode(&noise, ImageFormat::Png);
    assert!(
        encoded.len() > 1024 * 1024 && encoded.len() < IMAGE_BLOB_MAX,
        "the fixture must be over a megabyte and inside the modelled limit, got {} bytes",
        encoded.len()
    );
    encoded
}

/// A real PNG cut short: its signature and header are there, so the bytes NAME a format this
/// service reads, and the decoder cannot finish the picture.
fn truncated_png() -> Vec<u8> {
    let whole = png(64, 64);
    whole[..whole.len() / 3].to_vec()
}

/// `Image` naming the object staged at `key`.
fn staged_image(key: &str) -> Value {
    json!({ "S3Object": { "Bucket": BUCKET, "Name": key } })
}

/// One `DetectText` call, with whatever members the row carries.
async fn detect_text(router: &MultiServiceRouter, body: Value) -> Reply {
    call(router, OPERATION, body).await
}

/// One `DetectText` call on `image` alone.
async fn detect_text_in(router: &MultiServiceRouter, image: Value) -> Reply {
    detect_text(router, json!({ "Image": image })).await
}

/// The emulator with this suite's two images staged in the object store.
async fn seeded() -> MultiServiceRouter {
    let router = harness_with_object_store();
    assert_eq!(
        s3(&router, &format!("/{BUCKET}"), &[]).await,
        200,
        "the image bucket must be created first"
    );
    for (key, bytes) in [
        (STAGED_PNG, png(320, 240)),
        (
            STAGED_JPEG,
            encode(&Portrait::one_face().render(), ImageFormat::Jpeg),
        ),
    ] {
        assert_eq!(
            s3(&router, &format!("/{BUCKET}/{key}"), &bytes).await,
            200,
            "the image {key:?} must be stored"
        );
    }
    router
}

/// What an answer about an image this operation READ carries: the status, the array of text
/// detected in it — empty, because reading a word off pixels is a model's work and no such
/// model ran — and the version of the detector that went over the frame.
fn assert_read(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: an image this operation reads is answered, got {} with {:?}",
        reply.status, reply.body
    );
    let detections = reply.field("TextDetections").unwrap_or_else(|| {
        panic!(
            "case {case:?}: a read image reports its TextDetections array, got {:?}",
            reply.body
        )
    });
    let detections = detections
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: TextDetections is an array, got {detections:?}"));
    assert!(
        detections.is_empty(),
        "case {case:?}: no text-detection model runs here, so no word is reported, got \
         {detections:?}"
    );
    assert_eq!(
        reply.string("TextModelVersion").as_deref(),
        Some(TEXT_MODEL_VERSION),
        "case {case:?}: an answer about a frame this detector read names the detector, got {:?}",
        reply.body
    );
}

/// What a refusal of this rule carries: the status, the envelope's `__type`, the body's own
/// `Code`, the condition's own wording, and no array of text about an image nothing read.
fn assert_refused(case: &str, reply: &Reply, code: &str, message: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        code,
        "case {case:?}: expected __type {code}, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("Code").as_deref(),
        Some(code),
        "case {case:?}: expected the body's own Code {code}, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("Message").as_deref(),
        Some(message),
        "case {case:?}: expected the message {message:?}, got {:?}",
        reply.body
    );
    assert!(
        reply.field("TextDetections").is_none(),
        "case {case:?}: a refusal reports no text, got {:?}",
        reply.body
    );
    assert!(
        reply.field("TextModelVersion").is_none(),
        "case {case:?}: no frame was read, so no detector is named, got {:?}",
        reply.body
    );
}

/// RULE: every image this operation can read is answered with the array of text detected in
/// it, whatever its format, its size, its dimensions and whichever way it was submitted — the
/// array empty, because no text-detection model runs in this process, and the version of the
/// detector that went over the frame beside it either way.
#[tokio::test]
async fn every_image_this_operation_reads_is_answered_with_the_text_detected_in_it() {
    let router = seeded().await;
    let portrait = Portrait::one_face();
    let rows: Vec<(&str, Value)> = vec![
        ("an inline PNG of a drawn portrait", bytes_image(&portrait.png())),
        (
            "the same portrait inline as JPEG",
            bytes_image(&encode(&portrait.render(), ImageFormat::Jpeg)),
        ),
        ("an inline PNG carrying no face", bytes_image(&png(64, 64))),
        ("an inline PNG one pixel on a side", bytes_image(&png(1, 1))),
        (
            "an inline PNG far inside the maximum dimension",
            bytes_image(&png(1_024, 16)),
        ),
        (
            // The bound itself: an image AT the maximum dimension is read, however many
            // pixels it holds in all.
            "an inline PNG exactly at the maximum dimension across",
            bytes_image(&png(MAX_DIMENSION, 1)),
        ),
        (
            "an inline PNG exactly at the maximum dimension down",
            bytes_image(&png(1, MAX_DIMENSION)),
        ),
        ("a staged PNG object of the store", staged_image(STAGED_PNG)),
        ("a staged JPEG object of the store", staged_image(STAGED_JPEG)),
    ];

    for (case, image) in rows {
        let reply = detect_text_in(&router, image).await;
        assert_read(case, &reply);
    }
}

/// RULE: the image is bounded by the model's own constraint on the inline member. An image
/// inside it is read however many bytes it carries; content past it never reaches the handler,
/// so the boundary refuses the request for the member it violated, naming the member path and
/// the modelled limit and quoting no value — a blob's content is never echoed back.
#[tokio::test]
async fn inline_content_is_bounded_by_the_models_own_constraint() {
    let router = seeded().await;

    assert_read(
        "a readable image of over a megabyte",
        &detect_text_in(&router, bytes_image(&megabyte_png())).await,
    );

    // Past the constraint the content need not be an image at all: the length is what the
    // boundary refuses it for, before anything is read off it.
    let past = vec![0u8; IMAGE_BLOB_MAX + 1];
    let reply = detect_text_in(&router, bytes_image(&past)).await;
    let case = "inline content one byte past the member limit";
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        "ValidationException",
        "case {case:?}: expected __type ValidationException, got {:?}",
        reply.body
    );
    let message = reply.string("message").unwrap_or_default();
    assert_eq!(
        message,
        format!(
            "1 validation error detected: Value at 'image.bytes' failed to satisfy constraint: \
             Member must have length less than or equal to {IMAGE_BLOB_MAX}"
        ),
        "case {case:?}: the clause names the member path and the modelled limit and quotes no \
         value, got {message:?}"
    );

    // The other end of the same constraint (`length 1..`): inline content carrying no byte is
    // content that was identified and violates the member's own length, so it is the
    // boundary's refusal too rather than anything about an image.
    let reply = detect_text_in(&router, json!({ "Bytes": "" })).await;
    let case = "inline content carrying no bytes at all";
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        "ValidationException",
        "case {case:?}: expected __type ValidationException, got {:?}",
        reply.body
    );
}

/// RULE: an image outside what this operation reads is refused in the class AWS answers that
/// condition with — the format it does not read, the dimensions it does not decode, an image
/// identifying no single source, an object of the store it cannot read — and never answered as
/// an image carrying no text.
#[tokio::test]
async fn an_image_this_operation_cannot_read_is_refused_in_the_class_for_the_condition() {
    let router = seeded().await;
    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "inline bytes that are no image at all",
            bytes_image(b"not-an-image-at-all"),
            "InvalidImageFormatException",
            INVALID_IMAGE_FORMAT_MESSAGE.to_string(),
        ),
        (
            "an inline PNG the decoder cannot finish",
            bytes_image(&truncated_png()),
            "InvalidImageFormatException",
            INVALID_IMAGE_FORMAT_MESSAGE.to_string(),
        ),
        (
            "an inline PNG one pixel past the maximum dimension across",
            bytes_image(&png(MAX_DIMENSION + 1, 1)),
            "InvalidImageFormatException",
            INVALID_IMAGE_FORMAT_MESSAGE.to_string(),
        ),
        (
            "an inline PNG one pixel past the maximum dimension down",
            bytes_image(&png(1, MAX_DIMENSION + 1)),
            "InvalidImageFormatException",
            INVALID_IMAGE_FORMAT_MESSAGE.to_string(),
        ),
        (
            "an image naming neither content source",
            json!({}),
            "InvalidParameterException",
            MISSING_CONTENT_MESSAGE.to_string(),
        ),
        (
            "an image naming both content sources",
            json!({
                "Bytes": aws_smithy_types::base64::encode(png(64, 64)),
                "S3Object": { "Bucket": BUCKET, "Name": STAGED_PNG },
            }),
            "InvalidParameterException",
            CONFLICTING_CONTENT_MESSAGE.to_string(),
        ),
        (
            "an S3 object the store does not serve",
            json!({ "S3Object": { "Bucket": "no-such-bucket", "Name": "no-such-key" } }),
            "InvalidS3ObjectException",
            UNREADABLE_OBJECT_MESSAGE.to_string(),
        ),
        (
            "an S3 address naming a bucket and no key",
            json!({ "S3Object": { "Bucket": BUCKET } }),
            "InvalidS3ObjectException",
            UNREADABLE_OBJECT_MESSAGE.to_string(),
        ),
    ];

    for (case, image, code, message) in rows {
        let reply = detect_text_in(&router, image).await;
        assert_refused(case, &reply, code, &message);
    }
}

/// RULE: this operation is narrowed to RECTANGLES. A region of interest stated by a polygon,
/// or stating no box at all, is the parameter that violated a constraint — refused with
/// `InvalidParameterException` and the condition's own sentence, this operation's name in the
/// polygon one — and refused BEFORE the image is resolved, so the image the request carries
/// cannot change the answer.
#[tokio::test]
async fn a_region_of_interest_that_is_no_rectangle_is_refused_before_the_image_is_read() {
    let router = seeded().await;
    let readable = bytes_image(&png(64, 64));
    let unreadable = json!({ "S3Object": { "Bucket": "no-such-bucket", "Name": "no-such-key" } });
    let polygon = polygon_unsupported_message(OPERATION);
    let polygon_points = |count: usize| -> Value {
        let points: Vec<Value> = (0..count)
            .map(|index| {
                let along = index as f64 / 10.0;
                json!({ "X": along, "Y": along })
            })
            .collect();
        json!({ "Polygon": points })
    };

    // (case, the image the request carries, the regions it states, the sentence it earns)
    let rows: Vec<(&str, Value, Vec<Value>, String)> = vec![
        (
            "its only region, stated by a three-point polygon",
            readable.clone(),
            vec![polygon_points(3)],
            polygon.clone(),
        ),
        (
            "a polygon of a single point",
            readable.clone(),
            vec![polygon_points(1)],
            polygon.clone(),
        ),
        (
            "a box first and a polygon second",
            readable.clone(),
            vec![boxed_region([1.0, 1.0, 0.0, 0.0]), polygon_points(4)],
            polygon.clone(),
        ),
        (
            // The region is refused before the image is resolved, so an image nothing could
            // have read still earns the parameter's refusal.
            "a polygon beside an image the store does not serve",
            unreadable.clone(),
            vec![polygon_points(2)],
            polygon.clone(),
        ),
        (
            "a region stating neither a box nor a polygon",
            readable.clone(),
            vec![json!({})],
            MISSING_BOUNDING_BOX_MESSAGE.to_string(),
        ),
        (
            "a region stating its box as null",
            readable.clone(),
            vec![json!({ "BoundingBox": null })],
            MISSING_BOUNDING_BOX_MESSAGE.to_string(),
        ),
        (
            "a region whose box states not one coordinate",
            readable.clone(),
            vec![json!({ "BoundingBox": {} })],
            MISSING_BOUNDING_BOX_MESSAGE.to_string(),
        ),
        (
            "a region stating no box beside an image the store does not serve",
            unreadable,
            vec![json!({})],
            MISSING_BOUNDING_BOX_MESSAGE.to_string(),
        ),
    ];

    for (case, image, regions, message) in rows {
        let reply = detect_text(
            &router,
            json!({ "Image": image, "Filters": { "RegionsOfInterest": regions } }),
        )
        .await;
        assert_refused(case, &reply, "InvalidParameterException", &message);
    }
}

/// RULE, the other half: what the operation refuses is a region that is no stated rectangle, so
/// every `Filters` the model admits beside that — no filters at all, the empty region list, one
/// box, as many boxes as the model admits, and a word filter at either end of its range — is
/// answered with the text read off the image, which is the same answer as for a request
/// carrying no filter at all.
#[tokio::test]
async fn every_filter_the_model_admits_is_answered_with_the_text_read_off_the_image() {
    let router = seeded().await;
    let image = bytes_image(&Portrait::one_face().png());
    let every_box: Vec<Value> = (0..MAX_REGIONS_OF_INTEREST)
        .map(|index| {
            let step = index as f64 / 100.0;
            boxed_region([0.5, 0.25, step, step])
        })
        .collect();

    let rows: Vec<(&str, Value)> = vec![
        ("no Filters member at all", json!({ "Image": image })),
        (
            "Filters stating neither member",
            json!({ "Image": image, "Filters": {} }),
        ),
        (
            "the empty region list the model admits",
            json!({ "Image": image, "Filters": { "RegionsOfInterest": [] } }),
        ),
        (
            "one region stated by its box",
            json!({
                "Image": image,
                "Filters": { "RegionsOfInterest": [boxed_region([0.5, 0.25, 0.125, 0.75])] },
            }),
        ),
        (
            "as many regions as the model admits, every one a box",
            json!({ "Image": image, "Filters": { "RegionsOfInterest": every_box } }),
        ),
        (
            // `MinConfidence` is `Percent`, `range 0..100`
            // (`smithy_query(query="shape",shape="DetectionFilter")`), so both ends of it and
            // the documented default are rows.
            "a word filter at the bottom of its confidence range",
            json!({ "Image": image, "Filters": { "WordFilter": { "MinConfidence": 0.0 } } }),
        ),
        (
            "a word filter at the documented default confidence",
            json!({ "Image": image, "Filters": { "WordFilter": { "MinConfidence": 80.0 } } }),
        ),
        (
            "a word filter at the top of its confidence range",
            json!({ "Image": image, "Filters": { "WordFilter": { "MinConfidence": 100.0 } } }),
        ),
        (
            // `MinBoundingBoxHeight` / `MinBoundingBoxWidth` are `range 0..1` (same query).
            "a word filter bounding the box of a word",
            json!({
                "Image": image,
                "Filters": {
                    "WordFilter": {
                        "MinConfidence": 55.5,
                        "MinBoundingBoxHeight": 0.0,
                        "MinBoundingBoxWidth": 1.0,
                    },
                },
            }),
        ),
        (
            "both filter members at once",
            json!({
                "Image": image,
                "Filters": {
                    "WordFilter": { "MinConfidence": 90.0 },
                    "RegionsOfInterest": [boxed_region([1.0, 1.0, 0.0, 0.0])],
                },
            }),
        ),
    ];

    for (case, body) in rows {
        let reply = detect_text(&router, body).await;
        assert_read(case, &reply);
    }
}

/// RULE: the version reported names the detector this service DEPLOYS, so it is one string for
/// the whole service — the same for an image submitted inline and one taken from the store, for
/// either format this service reads, for any dimensions, and whatever `Filters` narrow the
/// answer — and nothing of the request can appear in it.
#[tokio::test]
async fn the_version_reported_names_the_deployed_detector_and_not_the_request() {
    let router = seeded().await;
    let rows: Vec<(&str, Value)> = vec![
        (
            "an inline PNG",
            json!({ "Image": bytes_image(&png(48, 32)) }),
        ),
        (
            "an inline JPEG of a drawn portrait",
            json!({
                "Image": bytes_image(&encode(&Portrait::one_face().render(), ImageFormat::Jpeg)),
            }),
        ),
        (
            "a single-pixel inline PNG",
            json!({ "Image": bytes_image(&png(1, 1)) }),
        ),
        (
            "a PNG at the maximum dimension across",
            json!({ "Image": bytes_image(&png(MAX_DIMENSION, 1)) }),
        ),
        (
            "a staged PNG object of the store",
            json!({ "Image": staged_image(STAGED_PNG) }),
        ),
        (
            "a staged JPEG object of the store",
            json!({ "Image": staged_image(STAGED_JPEG) }),
        ),
        (
            "a region of interest narrowing the answer",
            json!({
                "Image": bytes_image(&png(64, 64)),
                "Filters": { "RegionsOfInterest": [boxed_region([0.25, 0.25, 0.5, 0.5])] },
            }),
        ),
        (
            "a word filter at the top of its confidence range",
            json!({
                "Image": bytes_image(&png(64, 64)),
                "Filters": { "WordFilter": { "MinConfidence": 100.0 } },
            }),
        ),
    ];

    let mut reported: Vec<(&str, String)> = Vec::new();
    for (case, body) in rows {
        let reply = detect_text(&router, body).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: an image this operation reads is answered, got {} with {:?}",
            reply.status, reply.body
        );
        let version = reply.string("TextModelVersion").unwrap_or_else(|| {
            panic!(
                "case {case:?}: an answer about a read frame names the detector, got {:?}",
                reply.body
            )
        });
        reported.push((case, version));
    }

    for (case, version) in &reported {
        assert_eq!(
            version, TEXT_MODEL_VERSION,
            "case {case:?}: expected the deployed detector's version {TEXT_MODEL_VERSION:?}, \
             got {version:?}"
        );
        // A dotted version string, as the member carries on the wire: digits either side of
        // at least one dot, and nothing of the request's own image, bucket or key in it.
        let parts: Vec<&str> = version.split('.').collect();
        assert!(
            parts.len() >= 2
                && parts
                    .iter()
                    .all(|part| !part.is_empty() && part.chars().all(|digit| digit.is_ascii_digit())),
            "case {case:?}: expected a dotted version string, got {version:?}"
        );
    }
    let distinct: std::collections::BTreeSet<&String> =
        reported.iter().map(|(_, version)| version).collect();
    assert_eq!(
        distinct.len(),
        1,
        "the version is the deployed detector's, so every request must report the one string, \
         got {reported:?}"
    );
}

/// One region of interest stated by its BOUNDING BOX — `[Width, Height, Left, Top]`.
fn boxed_region(geometry: [f64; 4]) -> Value {
    let [width, height, left, top] = geometry;
    json!({ "BoundingBox": { "Width": width, "Height": height, "Left": left, "Top": top } })
}
