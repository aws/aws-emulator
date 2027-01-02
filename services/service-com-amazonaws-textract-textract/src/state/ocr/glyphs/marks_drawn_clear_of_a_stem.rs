// SPDX-License-Identifier: CC0-1.0

//! What a mark REPORTS about the marks its ink falls into against the ones the character it was
//! named is drawn with: the evidence the line settles a bare stem by ([`super::Named`],
//! [`crate::state::ocr::settle_dots`]).
//!
//! A face draws its `i` and its `j` as a stem with a dot standing clear above it, and a page's
//! own rendering can run that dot into its stem and leave ink shaped exactly like the bare stem
//! of an `l`: so which of the two such ink is cannot be read off the ink at all, and what every
//! mark therefore carries is the two facts the LINE settles it by — whether its own ink really
//! does fall into a mark of its own, and whether the character it was named is drawn with one
//! where the ink is a bare stem.
//!
//! Why the frame is what the rows vary. A mark is measured in the frame of its own line, scaled
//! by the capital height that line's marks agree on ([`super::line_of`]) — and a line of nothing
//! but small letters has no capital on it to measure, so what it measures is the height of its
//! own ASCENDERS, which a face sets above its capitals by up to about a sixth, or the height of
//! taller marks still where its own text stands beside a word set larger. The rows span that
//! range: at the foot of it a bare stem fills the frame as a template of an `l` does, and
//! towards the top of it the same ink fills the frame the template of an `i` fills — its stem
//! standing from the x-height to the baseline and its dot above it.
//!
//! The rows differ besides along the FACE the page was set in (the proportional sans-serif the
//! bank holds cuts of, another sans-serif it holds none of, and the serif family, whose `l`
//! carries a foot and serifs of its own) and the SIZE it was set at.
//!
//! The converse — that ink which really does fall into two marks is named the character drawn in
//! two — is [`super::ink_drawn_in_two_marks`], over the same rows.

use super::*;

/// The capital heights a line of nothing but small letters measures, as a share of the height
/// of its own ascenders: its ascenders themselves, up to a sixth above them (which is the most a
/// face sets its ascenders above its capitals — Helvetica sets the two alike, Noto Sans and
/// DejaVu Sans set the ascender about a twentieth above the capital), and the height of a word
/// set a fifth larger beside them.
pub(super) const MEASURED_CAPS: &[f32] = &[1.0, 1.05, 1.1, 1.15, 1.2];

/// The sizes the pages of a document are set at.
pub(super) const SIZES: &[f32] = &[20.0, 34.0];

/// The letters a face draws as a STEM WITH A MARK OF ITS OWN above it, of the printable ASCII
/// letters every face of the bank cuts: the dotted pair and no others (the characters of
/// [`super::STEMS`] are the same stem without one).
pub(super) const DOTTED: &[char] = &['i', 'j'];

/// The faces the rule is asserted over.
pub(super) fn faces() -> Vec<(&'static str, &'static [u8])> {
    vec![
        (
            "the proportional face the bank holds cuts of",
            ttf_noto_sans::REGULAR,
        ),
        ("a sans-serif the bank holds no cut of", dejavu::sans::regular()),
        (
            "the serif family, whose l carries a foot",
            dejavu::serif::regular(),
        ),
    ]
}

/// The mark `face` draws `ch` as at `size` pixels, measured in the frame of a line whose
/// capital height is `measured` times the height of that face's own ascender — which is what a
/// line carrying no capital measures off the marks it does carry.
///
/// `pub(super)`: [`super::ink_drawn_in_two_marks`] draws its own rows with this same renderer
/// rather than growing one of its own.
pub(super) fn mark_of(face: &'static [u8], size: f32, ch: char, measured: f32) -> Option<Mark> {
    let font =
        fontdue::Font::from_bytes(face, fontdue::FontSettings::default()).expect("the face parses");
    let ascent = font
        .horizontal_line_metrics(size)
        .map_or(size, |line| line.ascent);
    // Where the foot of the line falls, with room above it for the tallest mark of the face and
    // below it for a descender: every glyph of one face is placed against this, so two of them
    // stand on the same row whatever each inks.
    let pad = size.ceil().max(1.0) as isize;
    let baseline = pad + ascent.round() as isize;
    let placed = |ch: char| {
        let (metrics, bitmap) = font.rasterize(ch, size);
        if metrics.width == 0 || metrics.height == 0 {
            return None;
        }
        let (width, height) = (metrics.width, metrics.height);
        // `ymin` is how far the foot of the glyph's ink box stands above the baseline, so its
        // top row is that much more than its own height above it.
        let top = baseline - (height as isize + metrics.ymin as isize);
        let coverage = move |x: isize, y: isize| {
            let row = y - top;
            if x < 0 || row < 0 || x >= width as isize || row >= height as isize {
                return 0.0;
            }
            bitmap
                .get(row as usize * width + x as usize)
                .map_or(0.0, |ink| f32::from(*ink) / 255.0)
        };
        Some((coverage, width, (top.max(0) as usize) + height))
    };
    // The line of the ASCENDERS: the row the face's `l` stands on and how tall it is, which is
    // every measure a line of nothing but small letters has to go on.
    let ascenders = placed('l').and_then(|(ink, width, rows)| font_line(&ink, width, rows))?;
    let line = Line {
        baseline: ascenders.baseline,
        cap: ascenders.cap * measured,
    };
    let (ink, width, rows) = placed(ch)?;
    let own = extent(&ink, width, rows)?;
    Some(Mark::measure(&ink, own, line))
}

/// RULE: a mark whose ink is a BARE STEM reports whether the character it was named is drawn
/// with a mark of its own beside that stem — which is the one reading the ink itself cannot
/// settle, so it is reported for the line to settle and never left unsaid.
#[test]
fn a_bare_stem_reports_a_reading_drawn_with_a_mark_of_its_own() {
    let mut wrong: Vec<String> = Vec::new();
    for (case, face) in faces() {
        for size in SIZES {
            for measured in MEASURED_CAPS {
                let Some(mark) = mark_of(face, *size, 'l', *measured) else {
                    continue;
                };
                if !mark.is_bare_stem() {
                    continue;
                }
                let Some(named) = name_mark(&mark) else {
                    wrong.push(format!(
                        "case {case:?} at {size} pixels, capital height {measured} of the \
                         ascender: a bare stem must be named a character, got nothing"
                    ));
                    continue;
                };
                let row = format!(
                    "case {case:?} at {size} pixels, capital height {measured} of the ascender"
                );
                // The reading rests on a character drawn with a mark of its own exactly when the
                // character it names, or the letter it offers the word it stands in, is one of
                // the dotted letters — and such a reading of ink that carries no mark of its own
                // is reported as the line's to settle.
                let rests_on_a_dot = DOTTED.contains(&named.ch)
                    || named.letter.is_some_and(|offered| DOTTED.contains(&offered));
                if rests_on_a_dot != named.named_apart {
                    wrong.push(format!(
                        "{row}: a bare stem named {:?} offering {:?} to its word must report a \
                         reading drawn with a mark of its own as {rests_on_a_dot}, reported {}",
                        named.ch, named.letter, named.named_apart
                    ));
                }
                // And ink that carries no mark of its own is never the evidence that the page's
                // rendering KEPT one.
                if named.drawn_apart {
                    wrong.push(format!(
                        "{row}: ink that is one unbroken stroke must not report a mark of its \
                         own, named {:?}",
                        named.ch
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "every bare stem must report what its line settles it by, these did not: {wrong:#?}"
    );
}
