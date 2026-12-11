// SPDX-License-Identifier: CC0-1.0

//! The TEXT a submitted image carries, and the areas of a frame a text analysis is narrowed
//! to.
//!
//! Both halves are shared, because both are the same rule for every text analysis of this
//! API — the synchronous one over a submitted image and the asynchronous one over a stored
//! video — so neither operation carries its own copy of it.
//!
//! ## What is established about the image, and what is read off it
//!
//! A text analysis of a submitted image READS the image: the bytes come from wherever the
//! request put them ([`image_source::image_bytes`] — inline, or an object of this emulator's
//! own Amazon S3) and go through the one decode every analysis of a submitted image goes
//! through ([`face_detection::decoded_image`]), so the calling operation's own content
//! ceiling, its dimensions and the formats this service reads ("the image must be either a
//! .png or .jpeg formatted file") are what decide whether there is an image to analyse at
//! all, and an image outside any of them is answered with the modelled error for the
//! condition it is outside rather than with an empty result.
//!
//! WHICH WORDS a frame shows, and which lines they belong to, is the reading of a
//! text-detection MODEL — which is why every reported detection carries a `Confidence`
//! (`smithy_query(query="shape",shape="TextDetection")`) — and no such model runs in this
//! process. So a decoded image reports NO detection rather than one nothing read: a
//! `DetectedText` this service invented would be a word no caller's image carries. The same
//! answer the asynchronous analysis gives for the same reason.
//!
//! ## The version reported beside the detections
//!
//! The version an answer reports ([`TEXT_MODEL_VERSION`]) is the identity of the detector
//! this service DEPLOYS, not a property of what it read: a frame this detector read and found
//! no word in was still read by it, so the answer names it. Which is why the version belongs
//! to every answer about a frame this detector went over, and to no answer about media whose
//! pictures were never decoded for it.

use super::face_detection;
use super::image_source::{self, ImageLimits, UnreadableImage};
use crate::ops::types::{Image, InvalidParameterException, RegionOfInterest, TextDetection};

/// The version of the text-detection model that read a frame, which `DetectText` reports in
/// `TextModelVersion` — "the model version used to detect text"
/// (`smithy_query(query="operation",operation="DetectText")`). It is an opaque string on the
/// wire and an attribute of the detector this service deploys rather than of any one request,
/// so one value is pinned for it — the same one every answer of this detector carries, exactly
/// as the label detector pins its own ([`super::label_detection::LABEL_MODEL_VERSION`]).
pub const TEXT_MODEL_VERSION: &str = "3.0";

/// The text in the image a request submitted — its own inline `Bytes`, or the object this
/// emulator's Amazon S3 holds at the location it named — read OFF the async worker.
///
/// `limits` are the largest image the calling operation analyses, as AWS publishes them for
/// that operation: see [`image_source::ImageLimits`].
pub async fn text_in_submitted_image(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    image: &Image,
    limits: ImageLimits,
) -> Result<Vec<TextDetection>, UnreadableImage> {
    let bytes = image_source::image_bytes(ctx, image, limits).await?;
    match ::tokio::task::spawn_blocking(move || text_in_image(&bytes, limits)).await {
        Ok(read) => read,
        Err(error) => {
            ::tracing::error!(error = %error, "detecting the text in an image did not complete");
            Err(UnreadableImage::NotAnalysed(
                "Detecting the text in the image did not complete".to_string(),
            ))
        }
    }
}

/// The text in one image's bytes: the image is decoded first, so an image this service does
/// not read is refused as what it is, and the words read off the decoded frame are reported.
///
/// CPU-bound: a request path reaches it through [`text_in_submitted_image`], which runs it on
/// the blocking pool.
pub fn text_in_image(
    bytes: &[u8],
    limits: ImageLimits,
) -> Result<Vec<TextDetection>, UnreadableImage> {
    Ok(text_in_decoded_frame(&face_detection::decoded_image(
        bytes, limits,
    )?))
}

/// The words and lines of text an already decoded frame shows.
///
/// NONE of them: reading a glyph off pixels is the text-detection model's work and no such
/// model runs in this process, so this analysis reports the empty list rather than a word,
/// a box or a confidence nothing measured. The frame is still what the caller submitted and
/// was still decoded, which is what the refusals around this call are about.
pub fn text_in_decoded_frame(decoded: &::image::DynamicImage) -> Vec<TextDetection> {
    let _ = decoded;
    Vec::new()
}

/// The modelled refusal of a region of interest a text analysis cannot be narrowed to, or
/// `None` when every region the request named is one it can.
///
/// A text analysis is narrowed to RECTANGLES, one per region: `RegionsOfInterest` "uses a
/// `BoundingBox` object to set the region of the image"
/// (`smithy_query(query="shape",shape="DetectTextFilters")`, and the same sentence on
/// `StartTextDetectionFilters`), while the `RegionOfInterest` shape the list is of models both
/// a `BoundingBox` and a `Polygon` member, because it is the one shape every region of this
/// API is stated by — the areas a stream processor watches are stated by polygons. Both
/// members are optional in the shape, so neither a region stated by a polygon nor a region
/// that states no box at all violates a modelled constraint, and the operation's own
/// validation is what refuses them:
///
/// * a region that STATES a polygon asks for an area that is not a rectangle, which no text
///   analysis of this API supports — whether it states a box beside it or not, and whatever
///   points the polygon carries;
/// * a region that states NO box has nothing to narrow the analysis to, since the box is what
///   states the area: its `BoundingBox` is left out, or stated as the null that carries not
///   one coordinate of a rectangle.
///
/// Each is answered with `InvalidParameterException` — "input parameter violated a
/// constraint" — worded for the condition by
/// [`super::modeled_error::polygon_region_of_interest_unsupported`] and
/// [`super::modeled_error::region_of_interest_without_bounding_box`]; `api` is the calling
/// operation, which is the one variable part of the first of those sentences. The unsupported
/// region is reported first: that a region is not a rectangle at all is the more basic of the
/// two, and a polygon region naming no box is refused for the polygon it states rather than
/// for the box it does not.
pub fn refused_region(
    api: &str,
    regions: Option<&[RegionOfInterest]>,
) -> Option<InvalidParameterException> {
    let regions = regions.unwrap_or_default();
    if regions.iter().any(|region| region.polygon.is_some()) {
        return Some(super::modeled_error::polygon_region_of_interest_unsupported(
            api,
        ));
    }
    if regions.iter().any(|region| {
        region.bounding_box.as_ref().is_none_or(|area| {
            [area.width, area.height, area.left, area.top]
                .iter()
                .all(Option::is_none)
        })
    }) {
        return Some(super::modeled_error::region_of_interest_without_bounding_box());
    }
    None
}
