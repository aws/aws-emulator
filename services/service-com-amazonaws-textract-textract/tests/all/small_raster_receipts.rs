// SPDX-License-Identifier: CC0-1.0

//! `AnalyzeExpense` over a receipt set at the SMALL rasters a document's own text is set at and
//! enlarged to be legible, end to end over the service's own wire.
//!
//! The rule under test, over a table of pages rather than one recorded page: `Block$Text` is
//! "the word or line of text that's recognized by Amazon Textract", so every `LINE` and `WORD`
//! block an expense document reports spells exactly the characters the page drew — none
//! invented between two the page drew, none swallowed — and the words are the words the page
//! set.
//!
//! `crate::receipt_lines_read_as_drawn` asserts that rule over pages set at a dozen pixels and
//! larger. What a page set SMALLER asks of it is the segmentation: at those rasters a face sets
//! a side bearing a fraction of a pixel, so a stroke of one character stands in the columns of
//! the next and enlarging spreads both into one run of ink. A client reading a receipt matches
//! its labels — `TOTAL`, `DATE`, `SUBTOTAL` — against that text, so a character invented inside
//! a label is a silent corruption: the response is a 200 whose `SummaryFields` are plausibly
//! shaped and whose label the client cannot find.
//!
//! The rows differ along what the rule generalises over: the raster the page was set at, the
//! face it was set in (the proportional face the recogniser holds cuts of, and a sans-serif it
//! holds none of), and the characters drawn.

use image::imageops::FilterType;
use image::{GrayImage, ImageFormat};
use serde_json::{json, Value};

use crate::document_extraction::{assert_block_graph, blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::{dark_on_light, outline_page};

/// How many times larger each page is made before it is submitted: enough that a page set a
/// dozen pixels to the line is legible, which is why a caller enlarges one at all.
const LARGER: u32 = 6;

/// One page of the table: the lines it draws, the face it is set in and the raster it is set at.
struct Receipt {
    case: &'static str,
    lines: &'static [&'static str],
    face: &'static [u8],
    size: f32,
}

/// The pages the rule is asserted over.
fn receipts() -> Vec<Receipt> {
    vec![
        Receipt {
            case: "a label of capitals and a dated total",
            lines: &["RECEIPT", "TOTAL $12.34", "DATE 01/02/2023"],
            face: ttf_noto_sans::REGULAR,
            size: 11.0,
        },
        Receipt {
            case: "the same receipt in a face the recogniser holds no cut of",
            lines: &["RECEIPT", "TOTAL $12.34", "DATE 01/02/2023"],
            face: dejavu::sans::regular(),
            size: 12.0,
        },
    ]
}

/// `page` enlarged [`LARGER`] times, which is what a caller does to a page whose text is too
/// small to read before submitting it.
fn enlarged(page: &GrayImage) -> GrayImage {
    image::imageops::resize(
        page,
        page.width() * LARGER,
        page.height() * LARGER,
        FilterType::Lanczos3,
    )
}

/// `text` with every run of whitespace taken as one space: WHERE a line sets its words apart is
/// `crate::word_breaks`' rule, and what this one is about is the characters and the words.
fn separated(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// RULE: the `LINE` and `WORD` text of an expense document read off a page set at a small
/// raster and enlarged is the characters that page was drawn with.
#[tokio::test]
async fn a_receipt_set_at_a_small_raster_is_read_as_the_characters_drawn() {
    let router = harness();
    for receipt in receipts() {
        let drawn = outline_page(receipt.lines, receipt.face, receipt.size, dark_on_light());
        let (status, body) = call(
            &router,
            "AnalyzeExpense",
            &json!({ "Document": raster_document(&enlarged(&drawn), ImageFormat::Png) }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?} at {} pixels: a legible page in a format Textract reads must be read, \
             got {status} with {body}",
            receipt.case, receipt.size
        );
        let documents = body
            .get("ExpenseDocuments")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            documents.len(),
            1,
            "case {:?} at {} pixels: a one-page document is one ExpenseDocument, got {body}",
            receipt.case,
            receipt.size
        );
        let blocks = blocks_of(&documents[0]);
        assert_block_graph(receipt.case, &body, &blocks, None);
        let lines: Vec<String> = texts_of(&blocks, "LINE")
            .iter()
            .map(|line| separated(line))
            .collect();
        assert_eq!(
            lines,
            receipt
                .lines
                .iter()
                .map(|line| separated(line))
                .collect::<Vec<_>>(),
            "case {:?} at {} pixels, enlarged {LARGER} times: the LINE blocks must spell the \
             lines drawn, got {lines:?}",
            receipt.case,
            receipt.size
        );
        let words = texts_of(&blocks, "WORD");
        assert_eq!(
            words,
            receipt
                .lines
                .iter()
                .flat_map(|line| line.split_whitespace())
                .map(ToString::to_string)
                .collect::<Vec<_>>(),
            "case {:?} at {} pixels: the WORD blocks must be the words the page sets, got \
             {words:?}",
            receipt.case,
            receipt.size
        );
    }
}
