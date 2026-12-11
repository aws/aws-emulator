// SPDX-License-Identifier: CC0-1.0

//! The same reading over the OTHER synchronous read path: `DetectDocumentText` on a page set at
//! a small raster and enlarged.
//!
//! The rule is `crate::small_raster_receipts`' — `Block$Text` is "the word or line of text
//! that's recognized by Amazon Textract", so every `LINE` and `WORD` block spells the characters
//! the page drew — asserted here through text detection rather than through expense analysis:
//! both synchronous paths derive their blocks from one reading of the submitted pixels, so the
//! characters of a page are the same characters whichever one was asked, and a defect in that
//! reading surfaces on both.
//!
//! TODO: this file belongs at `tests/all/small_raster_text_detection.rs`; it is here under this
//! name only because the tooling that added it could create a file but not rename one. Rename it
//! on the next touch of this suite.

use image::imageops::FilterType;
use image::ImageFormat;
use serde_json::json;

use crate::document_extraction::{blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::{dark_on_light, outline_page};

/// How many times larger the page is made before it is submitted.
const LARGER: u32 = 6;

/// The raster the page's text is set at before it is enlarged: a small one, which is why a
/// caller enlarges the page at all.
const SIZE: f32 = 12.0;

/// RULE: the lines of a page set at a small raster and enlarged are read as drawn through
/// `DetectDocumentText` too.
#[tokio::test]
async fn a_small_raster_page_is_read_as_drawn_through_text_detection() {
    let router = harness();
    let lines = &["RECEIPT", "TOTAL $12.34", "DATE 01/02/2023"];
    let drawn = outline_page(lines, ttf_noto_sans::REGULAR, SIZE, dark_on_light());
    let page = image::imageops::resize(
        &drawn,
        drawn.width() * LARGER,
        drawn.height() * LARGER,
        FilterType::Lanczos3,
    );
    let (status, body) = call(
        &router,
        "DetectDocumentText",
        &json!({ "Document": raster_document(&page, ImageFormat::Png) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a legible page in a format Textract reads must be read, got {status} with {body}"
    );
    let blocks = blocks_of(&body);
    let read: Vec<String> = texts_of(&blocks, "LINE")
        .iter()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(
        read,
        lines
            .iter()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>(),
        "a page set at {SIZE} pixels and enlarged {LARGER} times must be read as the lines it \
         was drawn with, got {read:?}"
    );
    let words = texts_of(&blocks, "WORD");
    assert_eq!(
        words,
        lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        "the WORD blocks must be the words the page sets, got {words:?}"
    );
}
