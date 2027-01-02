// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose lines are set in NOTHING BUT SMALL LETTERS, off the recogniser itself.
//!
//! The rule under test is the module's own — the characters reported are the characters drawn —
//! read here off the family of page that carries no CAPITAL on its lines. Two things about such
//! a page the reading has to get right, and a page whose every line carries a heading, a label
//! or a number does not ask it for:
//!
//! * a bare stem standing INSIDE one of its words is the SMALL letter. A capital stands where a
//!   word of small letters begins and nowhere else in it, so what such a mark is, is the
//!   position's to say ([`super::settle_stems`]) and not the hair by which the bank's nearest
//!   cut of the capital fitted ink whose own face the bank does not hold;
//! * and it is not the letter a face draws with a DOT above its x-height stem either. A mark is
//!   measured in the frame of its line, scaled by the capital height that line's marks agree on
//!   ([`glyphs::line_of`]), and a line with no capital on it has its own ASCENDERS to measure
//!   instead — or the taller marks of a word set larger beside its text. In such a frame an
//!   ascender-high bare stem fills the very cells a template of the dotted letter fills, and the
//!   one cell of difference left between the two is that dot: which of them the page drew is
//!   then the line's to settle ([`super::settle_dots`]), by the dots its rendering kept
//!   elsewhere on the same line.
//!
//! The rows differ along what the rule generalises over: the FACE the page is set in (the
//! proportional sans-serif the recogniser holds cuts of, one it holds none of, and the serif
//! family, whose `l` carries a foot and serifs of its own), the SIZE its text is set at, the
//! capital height the line itself measures (its own ascenders, and the taller marks of a word
//! set larger beside them), the SHEET the text stands on, and the coding the page is submitted
//! in. The lines are an address and a sentence of plain English, so the letters read are the
//! ascenders, the x-height letters, the descenders and the punctuation a page sets inside a word
//! alike.
//!
//! TODO: this file belongs at `src/state/ocr/lines_of_small_letters.rs`, which is the module it
//! is declared as; it is reached through a `#[path]` override only because the tooling that
//! added it could create a file but not rename one. Rename it and drop the override on the next
//! touch of this module.

use super::test_pages::characters;
use super::*;

/// The sheet the pages are drawn on: sized for a PAGE rather than for the text it carries,
/// which is how a caller's own renderer hands one over.
const SHEET: (u32, u32) = (1200, 300);

/// Where the text stands on it.
const MARGIN: usize = 40;

/// The lines the rule is asserted over: an address and a sentence, set with small letters and
/// nothing else.
const LINES: &[&str] = &[
    "contact billing@example.net for help",
    "the bridge crosses the wide river",
];

/// How much larger than the rest of its line the word set LARGE is drawn: enough that its
/// capitals stand clear above the ascenders of the small text beside them, which is what makes
/// the line measure its capital height off that word.
const LARGER: f32 = 1.2;

/// One run of a line: the text and the size it is set at.
type Run<'a> = (&'a str, f32);

/// Draw `lines` — each a row of runs set at the sizes each run names, on one baseline — with the
/// proportional outline face `face` on [`SHEET`], as a PNG.
fn page(lines: &[Vec<Run>], face: &[u8]) -> Vec<u8> {
    page_on(lines, face, SHEET, false)
}

/// The same on a sheet of `sheet` pixels, lossily coded where `lossy`.
fn page_on(lines: &[Vec<Run>], face: &[u8], sheet: (u32, u32), lossy: bool) -> Vec<u8> {
    let ground = 255u8;
    let font =
        fontdue::Font::from_bytes(face, fontdue::FontSettings::default()).expect("the face parses");
    // The row each line's glyphs stand on and the pitch between them: the largest size the line
    // carries sets both, since every run of one line stands on one baseline.
    let largest = |line: &[Run]| {
        line.iter()
            .map(|(_, size)| *size)
            .fold(0.0f32, f32::max)
            .max(1.0)
    };
    let (width, height) = sheet;
    let mut drawn = image::GrayImage::from_pixel(width, height, image::Luma([ground]));
    let mut baseline = MARGIN;
    for line in lines {
        let metrics = font
            .horizontal_line_metrics(largest(line))
            .expect("the face sets its lines");
        baseline += metrics.ascent as usize;
        let mut pen = MARGIN as f32;
        for (text, size) in line {
            for ch in text.chars() {
                let (glyph, bitmap) = font.rasterize(ch, *size);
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
                        let outside = at_x < 0
                            || at_y < 0
                            || at_x >= width as isize
                            || at_y >= height as isize;
                        if outside {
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
                pen += font.metrics(ch, *size).advance_width;
            }
        }
        baseline += metrics.new_line_size.ceil() as usize - metrics.ascent as usize;
    }
    let mut out = Cursor::new(Vec::new());
    let format = if lossy {
        ImageFormat::Jpeg
    } else {
        ImageFormat::Png
    };
    drawn
        .write_to(&mut out, format)
        .expect("a grey page encodes");
    out.into_inner()
}

/// The lines of `page`, read back off the recogniser with the whitespace left out: WHERE a line
/// is broken into words is the separation rule's, not the reading's.
fn read(page: &[u8]) -> Vec<String> {
    match read_raster(page, ImageFormat::Png) {
        Ok(read) => read
            .text
            .lines()
            .map(characters)
            .filter(|line| !line.is_empty())
            .collect(),
        Err(error) => vec![format!("<{error:?}>")],
    }
}

/// RULE: the same lines read as the characters drawn when the page is handed over the way a
/// caller's renderer hands one over — the text set small in a corner of a sheet sized for a
/// PAGE, and coded losslessly or lossily.
#[test]
fn a_page_sized_sheet_of_small_letters_reads_as_the_characters_drawn() {
    let mut wrong: Vec<String> = Vec::new();
    // A sheet of the size a renderer hands over for a page of paper at the resolution a scan is
    // taken at, with the text set at the size a document's body text is set at.
    let sheet = (1700u32, 2200u32);
    let size = 34.0f32;
    for (case, face) in [
        ("the reference face", ttf_noto_sans::REGULAR),
        ("another sans-serif", dejavu::sans::regular()),
    ] {
        for lossy in [false, true] {
            let rows: Vec<Vec<Run>> = LINES.iter().map(|line| vec![(*line, size)]).collect();
            let drawn = page_on(&rows, face, sheet, lossy);
            let format = if lossy {
                ImageFormat::Jpeg
            } else {
                ImageFormat::Png
            };
            let got = match read_raster(&drawn, format) {
                Ok(read) => read
                    .text
                    .lines()
                    .map(characters)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<String>>(),
                Err(error) => vec![format!("<{error:?}>")],
            };
            let want: Vec<String> = LINES.iter().map(|line| characters(line)).collect();
            if got != want {
                wrong.push(format!("case {case:?}, lossy {lossy}: {got:?}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "every page-sized sheet must read as the lines it was drawn with, these did not: \
         {wrong:#?}"
    );
}

/// RULE: a page of nothing but small letters reads as the characters it was drawn with, in
/// either proportional face and at the sizes a document's text is set at.
#[test]
fn a_page_of_small_letters_reads_as_the_characters_drawn() {
    let mut wrong: Vec<String> = Vec::new();
    for (case, face, size) in [
        ("the reference face", ttf_noto_sans::REGULAR, 26.0f32),
        ("another sans-serif", dejavu::sans::regular(), 20.0),
        ("another sans-serif", dejavu::sans::regular(), 34.0),
        // A SERIF face, whose `l` carries a foot and serifs of its own: the bank holds cuts of
        // the family, and the nearest of them to a page set at this size draws that letter with
        // ink the page's own rendering did not leave — which is exactly the mark whose reading
        // the word it stands in has to settle.
        ("the serif family", dejavu::serif::regular(), 44.0),
    ] {
        let rows: Vec<Vec<Run>> = LINES.iter().map(|line| vec![(*line, size)]).collect();
        let got = read(&page(&rows, face));
        let drawn: Vec<String> = LINES.iter().map(|line| characters(line)).collect();
        if got != drawn {
            wrong.push(format!("case {case:?} at {size} pixels: {got:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "every page must read as the lines it was drawn with, these did not: {wrong:#?}"
    );
}

/// The letters a face draws as a STEM WITH A MARK OF ITS OWN above it, of the printable ASCII
/// letters every face of the bank cuts: the dotted pair and no others (the characters of
/// `glyphs::STEMS` are that same stem without one).
const DOTTED: &[char] = &['i', 'j'];

/// RULE: the same lines are read with no more DOTTED letters than they were drawn with when the
/// line measures its capital height off a word set LARGER among them, so every small mark of it
/// fills a frame scaled by a capital height no letter of that text has — a bare stem included.
///
/// The whole of such a line is not asserted: a frame whose capital height stands a sixth above
/// the line's own is a frame every mark of the line is measured short in, and what that costs
/// the letters drawn around a shoulder or an arch is not this rule's. What IS this rule's is
/// that no mark of it comes back as a letter drawn with a dot the page never drew.
#[test]
fn small_letters_beside_a_word_set_larger_read_no_dotted_letter_they_were_not_drawn_with() {
    let mut wrong: Vec<String> = Vec::new();
    let dots = |text: &str| text.chars().filter(|ch| DOTTED.contains(ch)).count();
    for (case, face, size) in [
        ("the reference face", ttf_noto_sans::REGULAR, 26.0f32),
        ("another sans-serif", dejavu::sans::regular(), 20.0),
    ] {
        let label = "LEDGER ";
        let rows: Vec<Vec<Run>> = LINES
            .iter()
            .map(|line| vec![(label, size * LARGER), (*line, size)])
            .collect();
        let got = read(&page(&rows, face));
        for (row, line) in LINES.iter().enumerate() {
            let drawn = dots(&characters(&format!("{label}{line}")));
            let read = got.get(row).map_or(0, |line| dots(line));
            if read > drawn {
                wrong.push(format!(
                    "case {case:?} at {size} pixels: line {row} was drawn with {drawn} of \
                     {DOTTED:?} and was read with {read} of them, as {:?}",
                    got.get(row)
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "no line may be read with a dotted letter it was not drawn with, these were: {wrong:#?}"
    );
}
