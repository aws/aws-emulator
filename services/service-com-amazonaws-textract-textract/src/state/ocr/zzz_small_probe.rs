// SPDX-License-Identifier: CC0-1.0

//! Reading the NUMBERS a document sets at a small raster, off the recogniser itself.
//!
//! A face cuts its figures and its round letters from one set of letterforms — the ring of its
//! nought against the ring of its round capital, the spine of its five against the spine of its
//! ess — and what tells two of those apart is a detail the raster a document's text is set at
//! may not carry at all. Inside a NUMBER the question answers itself: every character of a
//! number is a figure, and the marks a number is written with — the point of an amount, the
//! solidus of a date, the currency sign — are the marks the page set there and not the letters
//! their ink is also shaped like.
//!
//! The rows differ along what the rule generalises over: the kind of number (a date, an amount,
//! a plain figure run), which letterform-sharing figures it carries, the punctuation it is
//! written with, and the raster it was set at.
//!
//! TODO: this file belongs at `src/state/ocr/numbers_of_a_small_raster.rs`, which is the module
//! it is declared as; it is reached through a `#[path]` override only because the tooling that
//! added it could create a file but not rename one. Rename it and drop the override on the next
//! touch of this module.

use super::small_rasters::{read_lines, LARGER};

/// The numbers the rule is asserted over, as a document sets them — beside the label that names
/// one, where that is how a page sets it — each with the raster it is set at.
const NUMBERS: &[(&str, f32)] = &[
    // A date: noughts standing among figures, with a solidus set tight against each of them.
    ("01/02/2023", 10.0),
    ("11/30/2026", 12.0),
    // An amount: a currency sign and a point set inside the figures.
    ("SUBTOTAL $9.00", 12.0),
    // A figure run with no punctuation in it at all.
    ("ORDER NO 4821", 12.0),
];

/// Every character of a number set at a small raster and enlarged is the figure or the mark the
/// page drew there.
#[test]
fn a_number_set_at_a_small_raster_is_read_as_the_figures_drawn() {
    for (number, size) in NUMBERS.iter().copied() {
        let got = read_lines(&[number], ttf_noto_sans::REGULAR, size);
        assert_eq!(
            got,
            vec![number.to_string()],
            "case {number:?} at {size} pixels, enlarged {LARGER} times: every character of a \
             number is the figure or the mark the page drew"
        );
    }
}
