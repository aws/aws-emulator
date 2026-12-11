// SPDX-License-Identifier: CC0-1.0

//! Reading a page set at the SMALL rasters a document's own text is set at and enlarged to be
//! legible, off the recogniser itself.
//!
//! [`super::upscaled`] and [`super::receipts`] read pages set at a dozen pixels and larger.
//! What a page set SMALLER asks of the reading, and those do not, is that the segmentation and
//! the naming survive a rendering that leaves nothing of a character's own detail: at those
//! rasters the face sets a counter one pixel across and a side bearing a fraction of one, so a
//! stroke of one character stands in the columns of the next and the enlargement spreads both
//! into one run of ink. The reading of such a run then has to report the characters the page
//! drew there and NOTHING ELSE — not the single character their joined ink is shaped like, not
//! the sliver a cut takes off a stroke, and not the letter a face cuts from the same
//! letterform as the figure the page set.
//!
//! The rule is the module's own and it holds for every character alike: the characters
//! reported are the characters drawn. The rows differ along what it generalises over — the
//! raster the page was set at, the FACE it was set in (the proportional face the recogniser
//! holds cuts of, and a sans-serif it holds none of, which is what any other renderer sets a
//! page in), and the characters drawn: a word of capitals standing around a bare stem, a date
//! of figures a solidus stands inside, an amount carrying its own sign and point, and a
//! receipt's whole label/value block.

use super::*;

/// How many times larger each page is made before it is read: enough that a page set a dozen
/// pixels to the line is legible, which is why a caller enlarges one at all.
pub(super) const LARGER: u32 = 6;

/// One row of the table: what the page draws, the face it is set in and the raster it is set
/// at.
struct Page {
    case: &'static str,
    lines: &'static [&'static str],
    face: &'static [u8],
    size: f32,
}

/// Draw `lines` with the outline face `face` at `size` pixels and enlarge the page [`LARGER`]
/// times, as a PNG.
///
/// The enlargement is the `image` crate's Lanczos resampling, which is what an image editor, a
/// viewer or a browser enlarges a page with: every stroke of the result is a ramp several
/// pixels wide, and the ramps of two marks the page set a pixel apart meet.
fn page(lines: &[&str], face: &[u8], size: f32) -> Vec<u8> {
    let ground = 255u8;
    let font = fontdue::Font::from_bytes(face, fontdue::FontSettings::default())
        .expect("the outline face parses");
    let metrics = font
        .horizontal_line_metrics(size)
        .expect("the outline face sets its lines");
    let pitch = metrics.new_line_size.ceil() as usize;
    let margin = (size * 1.5).ceil() as usize;
    let width = margin * 2
        + lines
            .iter()
            .map(|line| {
                line.chars()
                    .map(|ch| font.metrics(ch, size).advance_width.ceil() as usize)
                    .sum::<usize>()
            })
            .max()
            .unwrap_or(0);
    let height = margin * 2 + lines.len() * pitch;
    let mut drawn =
        image::GrayImage::from_pixel(width as u32, height as u32, image::Luma([ground]));
    for (row, line) in lines.iter().enumerate() {
        let baseline = margin + row * pitch + metrics.ascent.ceil() as usize;
        let mut pen = margin as f32;
        for ch in line.chars() {
            let (glyph, bitmap) = font.rasterize(ch, size);
            for y in 0..glyph.height {
                for x in 0..glyph.width {
                    let coverage = bitmap[y * glyph.width + x];
                    if coverage == 0 {
                        continue;
                    }
                    // `ymin` is how far the foot of the glyph's ink box stands above the
                    // baseline, so its top row is that much more than its height above it.
                    let at_x = pen as isize + glyph.xmin as isize + x as isize;
                    let above = glyph.height as isize + glyph.ymin as isize;
                    let at_y = baseline as isize - above + y as isize;
                    if at_x < 0 || at_y < 0 || at_x >= width as isize || at_y >= height as isize {
                        continue;
                    }
                    let (at_x, at_y) = (at_x as u32, at_y as u32);
                    let held = drawn.get_pixel(at_x, at_y).0[0];
                    drawn.put_pixel(
                        at_x,
                        at_y,
                        image::Luma([held.min(ground.saturating_sub(coverage))]),
                    );
                }
            }
            pen += font.metrics(ch, size).advance_width;
        }
    }
    let enlarged = image::imageops::resize(
        &drawn,
        width as u32 * LARGER,
        height as u32 * LARGER,
        image::imageops::FilterType::Lanczos3,
    );
    let mut out = Cursor::new(Vec::new());
    enlarged
        .write_to(&mut out, ImageFormat::Png)
        .expect("a grey page encodes as a PNG");
    out.into_inner()
}

/// The pages the rule is asserted over.
fn pages() -> Vec<Page> {
    vec![
        Page {
            // A word of capitals whose bare stem stands between two of them: the stroke the
            // letter before it reaches into its columns is no part of the character it is, and
            // a reading that takes that stroke in reports the one letter their joined ink is
            // shaped like.
            case: "a word of capitals standing around a bare stem",
            lines: &["RECEIPT"],
            face: ttf_noto_sans::REGULAR,
            size: 10.0,
        },
        Page {
            case: "the same word in a face the recogniser holds no cut of",
            lines: &["RECEIPT"],
            face: dejavu::sans::regular(),
            size: 10.0,
        },
        Page {
            // Every character of a number is a figure, noughts included: the ring of a nought
            // and the ring of a round capital are one letterform, and which of the two a mark
            // is, is settled by the word it stands in.
            case: "a date of figures a solidus stands inside",
            lines: &["01/02/2023"],
            face: ttf_noto_sans::REGULAR,
            size: 10.0,
        },
        Page {
            case: "a labelled date in another face",
            lines: &["DATE 01/02/2023"],
            face: dejavu::sans::regular(),
            size: 10.0,
        },
        Page {
            // The sign and the point a page sets inside an amount are marks the number is
            // written with, not the letters their ink is also shaped like.
            case: "an amount carrying its own sign and point",
            lines: &["TOTAL $12.34"],
            face: ttf_noto_sans::REGULAR,
            size: 11.0,
        },
        Page {
            case: "a labelled date",
            lines: &["DATE 01/02/2023"],
            face: ttf_noto_sans::REGULAR,
            size: 11.0,
        },
        Page {
            case: "a receipt's label and value lines",
            lines: &["RECEIPT", "TOTAL $12.34", "DATE 01/02/2023"],
            face: ttf_noto_sans::REGULAR,
            size: 12.0,
        },
        Page {
            case: "a receipt's label and value lines in another face",
            lines: &["RECEIPT", "TOTAL $12.34", "DATE 01/02/2023"],
            face: dejavu::sans::regular(),
            size: 12.0,
        },
    ]
}

/// The lines `lines`, set in `face` at `size` pixels and enlarged, as the recogniser reads
/// them back: one entry per line of ink, every run of whitespace taken as one space.
///
/// `pub(super)`: [`super::numbers_of_a_small_raster`] reads its own pages through this same
/// renderer rather than growing one of its own.
pub(super) fn read_lines(lines: &[&str], face: &'static [u8], size: f32) -> Vec<String> {
    let read = read_raster(&page(lines, face, size), ImageFormat::Png).unwrap_or_else(|error| {
        panic!("case {lines:?} at {size} pixels: a legible page must be read, got {error:?}")
    });
    read.text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

/// A page set at the rasters a document's own text is set at and enlarged to be legible is read
/// as the characters it was drawn with — no character invented between two the page drew, none
/// swallowed, and no figure read as the letter its letterform is shared with.
#[test]
fn a_page_set_at_a_small_raster_is_read_as_the_characters_drawn() {
    for page_of in pages() {
        let got = read_lines(page_of.lines, page_of.face, page_of.size);
        let drawn: Vec<String> = page_of
            .lines
            .iter()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        assert_eq!(
            got, drawn,
            "case {:?} at {} pixels, enlarged {LARGER} times: the characters drawn must be the \
             characters read",
            page_of.case, page_of.size
        );
    }
}

/// The confidence such a page is read with is the score its characters were named at.
#[test]
fn a_page_set_at_a_small_raster_reports_the_score_it_was_read_with() {
    let read = read_raster(
        &page(&["RECEIPT", "TOTAL $12.34"], ttf_noto_sans::REGULAR, 11.0),
        ImageFormat::Png,
    )
    .expect("a legible page must be read");
    assert!(
        read.confidence > 0.0 && read.confidence <= 100.0,
        "the confidence reported must be the score the characters were read with, got {}",
        read.confidence
    );
}
