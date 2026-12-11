// SPDX-License-Identifier: CC0-1.0

//! Naming the characters a line of ink is drawn with: the recognition stage of
//! [`super::read_raster`].
//!
//! A mark is named by comparing it against a BANK of templates — every printable ASCII
//! glyph of four typeface families, at several sizes and weights — and taking the character
//! of the template whose ink it shares most of ([`Mark::agreement_above`], the Sørensen-Dice
//! coefficient of the two). Nothing here looks at the request, at a digest or at the text
//! of anything: a character is reported only because the ink the page carries is shaped
//! like that character's.
//!
//! The families are what a document is really set in, because a mark is named after the
//! template it is shaped most like and nothing else: an 8x8 bitmap font, a pre-rasterised
//! sans-serif face at several weights and rasters, the X11 fixed faces at every raster they
//! are cut at — and a PROPORTIONAL outline face, rasterised here at the sizes a page is set
//! at. The first three are monospaced, and a monospaced cut is not the same letterform as a
//! proportional one: it grows serifs on the narrow letters and takes the shoulders off the
//! wide ones, which is exactly the ink that reads as another character when nothing shaped
//! like a proportional letter is there to match it.
//!
//! ## One frame for both sides
//!
//! What makes a page drawn in a face NO template comes from readable is that a mark and a
//! template are measured the same way. A mark is resampled into a frame anchored on the
//! line it sits in — the row that line's glyphs stand on, scaled by the height of its
//! capitals ([`Line`]) — rather than over its own bounding box, so the grid records the
//! mark's size, its shape and where it sits against the baseline at once: a full stop inks
//! a cell or two at the foot of the frame, a capital fills its middle, a comma hangs below
//! it, and a mark too tall or too wide to be a character of its line (a ruling line, or two
//! letters whose ink runs together) fills a frame no glyph fills and is named nothing at
//! all. A template is resampled into the same frame, taken from its own font's capitals, so
//! the two grids are comparable whatever pixel size either was drawn at.
//!
//! Both grids are then blurred one cell wide, which is what lets a stroke that lands half a
//! cell off the template's still match it: at the sizes a page is drawn at, a stem is one or
//! two cells across.
//!
//! What a blurred grid cannot see is told apart by counting: how many SEPARATE strokes the
//! ink falls into and how many HOLES they enclose ([`shape_of`]), measured off the pixels of
//! the mark and of the template alike, so a character a face draws with a mark of its own —
//! the dot of a `j`, the bars of an equals sign — is not read off ink that is one unbroken
//! stroke, and one drawn around two counters — an `8`, a `B` — is not read off ink that
//! closes once.
//!
//! The frame is the line's own, so the capital height it is scaled by is read off the marks
//! the line carries ([`line_of`]): the height its flat capitals agree on, since the round
//! letters of a face overshoot them and the few letters that descend through the baseline
//! reach past them, and framing a line by either measures every mark on it against a
//! capital height no letter of it has.
//!
//! ## What it costs
//!
//! The bank is built once ([`bank`]) and holds a few hundred templates, so every mark is
//! compared against all of them. The comparison is therefore in two stages: a coarse measure
//! shortlists the templates worth a closer look ([`SHORTLIST`] of them) and only those are
//! compared on the fine grid, which keeps the work per mark a small multiple of the bank's
//! size. How many marks one page may hold is bounded by its caller
//! ([`super::MAX_GLYPHS_PER_PAGE`]).
//!
//! Each stage is also measured only as far as its answer can still change. Every comparison
//! carries the agreement it has to beat to matter — the best face found so far, the poorest
//! character the shortlist still holds, or the floor below which a character cannot enter the
//! reading at all ([`NAMING_FLOOR`]) — and a template whose remaining cells cannot carry it
//! past that is dropped where it stands ([`Grid::best_shifted_above`]). What the comparison
//! ANSWERS is untouched by this: a template is only ever dropped once the ink it has left is
//! too little to overtake the one that is winning.

use std::cmp::Ordering;
use std::sync::OnceLock;

use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::geometry::{Dimensions, OriginDimensions, Point, Size};
use embedded_graphics::image::{ImageDrawable, ImageRaw};
use embedded_graphics::mono_font::{ascii, MonoFont};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::primitives::Rectangle;
use embedded_graphics::Pixel;
use noto_sans_mono_bitmap::{get_raster, FontWeight, RasterHeight};

use super::{GlyphBox, Ink};

/// What the comparison this module makes SAW, and the test that holds the shortlist it
/// narrows to against the whole bank.
#[cfg(test)]
mod unused;

/// A figure and the letter it is cut from, over the bank's own cuts.
///
/// TODO: this file belongs at `src/state/ocr/glyphs/alike.rs`, which is the module it is
/// declared as; it is reached through a `#[path]` override only because the tooling that
/// added it could create a file but not rename one. Rename it and drop the override on the
/// next touch of this module.
#[cfg(test)]
#[path = "glyphs/alike_probe.rs"]
mod alike;

/// What a mark's ink is MADE OF: the strokes it falls into and the counters they enclose.
///
/// TODO: this file belongs at `src/state/ocr/glyphs/counted_ink.rs`; see the note in it.
#[cfg(test)]
#[path = "glyphs/zzdiag9.rs"]
mod counted_ink;

/// WHICH face of the bank a pair of characters is told apart in.
///
/// TODO: this file belongs at `src/state/ocr/glyphs/compared_in_one_face.rs`; see the note in
/// it.
#[cfg(test)]
#[path = "zzsweepjoin.rs"]
mod compared_in_one_face;

/// Why a comparison measured only as far as it can still change the answer gives the answer
/// an unbounded one gives.
#[cfg(test)]
#[path = "zprof.rs"]
mod bounds;

/// Telling apart the pairs of characters one stroke of a letterform separates.
#[cfg(test)]
#[path = "glyphs/zprobe.rs"]
mod letterform_pairs;

/// Which of a figure and the letter it is cut from a mark is.
#[cfg(test)]
mod figures_cut_from_letters;

/// The side of the grid a mark and a template are compared on.
const FINE: usize = 16;

/// How far a template is moved over a mark's frame when the two are laid against each other:
/// as they STAND and a cell every way around that.
///
/// Where a mark sits in its frame is measured off the line it stands on, and a line's baseline
/// and capital height are themselves read off the marks it carries, so a stroke lands within
/// about a cell of where the face that drew it lays it. The shift as the grids stand is first,
/// because a stroke lands where the template lays it far more often than a cell off it.
const SHIFTS: [(isize, isize); 9] = [
    (0, 0),
    (-1, -1),
    (-1, 0),
    (-1, 1),
    (0, -1),
    (0, 1),
    (1, -1),
    (1, 0),
    (1, 1),
];

/// How many CHARACTERS the proportions shortlist for the fine comparison. The shortlist is
/// of characters rather than of faces so that one character drawn in several faces cannot
/// crowd another off it.
const SHORTLIST: usize = 40;

/// How many characters the grids themselves keep for the one-cell search of
/// [`Mark::agreement_above`], the last and closest step of the comparison.
const CLOSE_LOOK: usize = 10;

/// How far above its line's baseline a frame reaches, in capital heights: over the top of
/// an ascender, which stands a little above a capital.
const FRAME_ABOVE: f32 = 1.35;

/// How far below its line's baseline a frame reaches, in capital heights: under the foot of
/// a descender.
const FRAME_BELOW: f32 = 0.45;

/// How wide a frame is, in capital heights: wider than the widest Latin capital, so a
/// character's ink falls inside it and ink wider than any character does not.
const FRAME_WIDE: f32 = 1.8;

/// The share of a cell's ink a blurred cell keeps for itself, the rest being spread over
/// its eight neighbours: enough for a stroke a cell off the template's to meet it, without
/// washing a thin stroke out of the grid altogether.
const BLUR_CENTRE: f32 = 0.5;

/// How much of a mark's ink must be SHARED with the template that named it, as the
/// Sørensen-Dice coefficient of the two grids, for the character to be reported. Ink that
/// agrees with no glyph this well matched nothing, so it contributes no text.
pub(super) const MIN_MATCH: f32 = 0.52;

/// What one stroke or one hole of difference between a mark's ink and a template's costs
/// that template ([`shape_of`]): enough to settle two characters that are the same ink but
/// for the mark a face draws apart from the rest, or for where one of them closes — a `J`
/// against a `j`, a `6` against an `8` — which a grid blurred a cell wide can hardly tell
/// apart, and not so much that a stroke which merged with its neighbour, a counter that
/// filled in, or a stroke that broke, is read as another character.
const SHAPE_APART: f32 = 0.05;

/// The most a mark's ink and a character's cut may be held to stand apart in what each is MADE
/// of ([`Shape::apart`]): two strokes or counters of difference.
///
/// One stroke or one counter of difference is evidence about which character the ink is: it is
/// the stroke that closes the counter of an `8`, the dot a face draws its `i` apart from its
/// stem with. Several is evidence of something else — a page whose coding broke every stroke of
/// a character into pieces and left a pinhole of ground inside each of them counts a dozen of
/// either, and so does one whose letters ran together — and what the counts then say is that
/// the ink is speckled, not which of the bank's characters it is. Charged in full, such a mark
/// is held further from every character of the bank than any agreement can carry it and is read
/// as nothing at all, which is how a page of degraded text loses the words that ARE on it.
const MOST_SHAPE_APART: f32 = 2.0;

/// What a stroke or a counter a character HAS and a mark's ink has not costs that character,
/// as a share of what one the mark has and the character has not costs it ([`Shape::apart`]).
///
/// Half: a page's rendering takes detail away from the characters it draws and adds none, so
/// the ink of a mark one stroke or one counter short of a character is that character as the
/// page drew it — a stroke thinner than one pixel of its raster, a counter a pixel across
/// that filled in — as often as it is the character the bank draws with that stroke missing.
/// Not nothing, since the counts are what tells those two characters apart at all.
const STROKE_LOST: f32 = 0.5;

/// How much of the most ink any pixel of a mark carries a pixel must carry to stand for that
/// mark's SIDE in that row ([`sides_of`]): half, which is the middle of a stroke rather than
/// its anti-aliased edge or the halo a resampling left beside it.
const SIDE_INK: f32 = 0.5;

/// How much of the most ink any pixel of a mark carries the ink AROUND A COUNTER must carry for
/// that counter to be one of the character's ([`shape_of`]): a quarter, which is well inside the
/// anti-aliased edge of a stroke and clear of the halo a resampling leaves between two of them.
///
/// A counter is ground the character's own STROKES enclose. Ground closed only where the edges
/// of two strokes the page's rendering ran together meet — the tail of a figure that reached its
/// own bowl, a waist a resampling pinched shut — is not a counter of the character, and counting
/// it reads the page's rendering of a character as another character.
const HOLE_INK: f32 = 0.25;

/// How far a SIDE is measured as straying at all ([`sides_of`]): half a capital height, which is
/// as far from a stem as the side of a letter can turn. Ink that strays further than that across
/// its rows has no side to speak of — it is a diagonal, a stroke drawn at a slant — and how far
/// past this it reaches says nothing more about which character it is.
const MOST_STRAY: f32 = 0.5;

/// What share of a mark's own ROWS is left out at each end of its side's spread
/// ([`spread_of`]): a tenth, which is the row or two of a mark of any ordinary size whose side
/// the page's own rendering moved, and never so many that the rows where a bowl turns away from
/// a stem are left out with them.
const SIDE_ROWS: f32 = 0.1;

/// How far apart ONE FACE's two cuts of two characters must be set for the WIDTH to say which
/// of them a mark is ([`set_apart`]): half a cell of the frame's grid, which is [`FRAME_WIDE`]
/// capital heights across its [`FINE`] cells.
///
/// Less than that and the two cuts stand inside the very cell the blur and the one-cell search
/// cover, so the width adds nothing to what the grids already measured; more and it is a
/// difference of the letterform that nothing else here measures.
const WIDTHS_ALIKE: f32 = FRAME_WIDE / (2.0 * FINE as f32);

/// What a mark's ink and a character's differing in how straight their SIDES run costs that
/// character ([`sides_of`]), per capital height of difference.
///
/// Scaled so that the difference between a stem standing the whole height of a letter and a
/// bowl turning away from it — a quarter of a capital or so, which is what separates a `B` from
/// an `8` and a `D` from an `O` — costs about what one stroke of a letterform costs
/// ([`SHAPE_APART`]). Not more: a mark whose side the page's own rendering moved — an apex the
/// anti-aliasing rounded off, a stem a lossy coding bent — is still the character it was drawn
/// as, and both sides together may not outweigh the grids the reading is taken from.
const SIDES_APART: f32 = 0.15;

/// What a capital height of difference between where a mark stands on its line and where a
/// template stands on its own costs that template ([`Mark::stands_apart`]).
///
/// A fraction, because what the two numbers measure is already a fraction of a capital
/// height: a template a tenth of a capital shorter than the mark, which is the cell the blur
/// and the one-cell search cover between them, is held a hair back, while one a quarter of a
/// capital shorter — the x-height of a small letter against the capital height of the capital
/// it is shaped like — is held back by about what one stroke of a letterform is worth. Not so
/// much that a mark whose own height the page left short — a character whose thin stroke
/// broke, an apex the anti-aliasing rounded off — is read as another character.
const STANDS_APART: f32 = 0.15;

/// How close two characters' agreements must stand for the BLURRED grids to have left which
/// of them a mark is undecided, so that the ink as each of them draws it settles the answer
/// ([`settled`]).
///
/// Blurring a grid a cell wide spreads a stroke over its neighbours, so two characters that
/// differ by one stroke of a letterform — a crossbar, a flat side, a counter that closes —
/// come out within about this of each other, while two characters that differ by a whole
/// letterform do not. How far apart that one stroke leaves them depends on the size and the
/// weight the page was drawn at: the heavier the stroke and the smaller the counter it
/// closes, the smaller the share of the grid that one letterform covers and the nearer the
/// two readings stand — so the window has to cover the spread a single stroke of difference
/// accounts for at any of those sizes, and the sharp ink then settles which character it is.
const TIED: f32 = 0.05;

/// How much ink two characters must be DRAWN APART by, as a share of what one of them lays
/// down in all, for that ink to tell the two of them apart ([`told_apart`]).
///
/// A stroke of a letterform — the leg of an `R`, the arm of an `F`, the stroke that closes the
/// counter of an `8` — is a small part of the character it belongs to, and that is exactly the
/// part the comparison over the whole grid cannot see. Below this the two cuts are the same ink
/// but for the fraction of a cell two faces' renderings of one letterform differ by, which says
/// nothing about which character the page drew.
const DRAWN_APART: f32 = 0.04;

/// How much of the ink one character lays down and the other does not a mark must carry for it
/// to be that character rather than the other ([`told_apart`]): half of it, which is a stroke
/// the page drew rather than the halo its rendering left beside one.
const CARRIED_APART: f32 = 0.5;

/// How much more of what two characters are drawn apart by a mark must carry for that ink to
/// decide which of them it is ([`told_apart`]).
///
/// A margin rather than a hair: a page's own rendering takes part of every thin stroke away and
/// leaves a halo beside every other, so the share of a stroke a mark carries is measured to
/// within a good fraction of it, and a difference smaller than that is the rendering rather than
/// the letterform.
const APART_MARGIN: f32 = 0.15;

/// How much ink a mark and a template may have shared in the cells a comparison has not
/// reached, over and above what the rows left hold, before it gives up on that template: a
/// hair, so that a bound rounded a fraction of a cell short can never drop a template that
/// was about to win.
const BOUND_SLACK: f32 = 1e-6;

/// How well a character has to agree with a mark's ink for that agreement to be worth
/// measuring exactly.
///
/// A character agreeing less well than this is named no differently from one that agrees not
/// at all: the reading is taken from the character whose agreement is the best of them and
/// at least [`MIN_MATCH`], and from the ones standing within [`TIED`] or [`STEM_MARGIN`] of
/// it, so a character this far below the poorest reading there can be enters none of those.
/// The comparison therefore stops measuring a character the moment its agreement cannot
/// reach this.
const NAMING_FLOOR: f32 = MIN_MATCH - TIED - STEM_MARGIN;

/// The side of one glyph cell of the embedded 8x8 bitmap font.
pub(super) const FONT_CELL: usize = 8;

/// How much ink a pixel must carry to be part of a glyph's own extent when a template's
/// metrics are measured off it: an anti-aliased edge carries less.
const EXTENT_FLOOR: f32 = 0.4;

/// The most pixels ONE CELL of the grid is measured over on a side. NOT an AWS limit: a cell
/// of the frame covers a fraction of a capital height, so on a page whose capitals stand a
/// few dozen pixels tall every pixel of a cell is measured, while on one whose marks are as
/// tall as the page itself — a rule, a border, a stroke the length of a side — the cell's own
/// mean is taken over this many of them instead. It is what keeps the work of measuring one
/// mark a fixed amount rather than one that grows with the square of the page's own size.
const MAX_CELL_SAMPLES: usize = 8;

/// The most pixels ONE MARK's own ink is measured over on a side, for the same reason and in
/// the same way ([`MAX_CELL_SAMPLES`]): a mark of any ordinary size is measured pixel by
/// pixel, and one as large as a page is measured over this many of them.
const MAX_MARK_SAMPLES: usize = 64;

/// The step, in pixels, that measuring `span` pixels takes: every pixel of a span no longer
/// than `samples`, and one in every few of a longer one, so the measurement always costs at
/// most `samples` of them. Never zero.
fn stride_over(span: f32, samples: usize) -> usize {
    (span / samples as f32).ceil().max(1.0) as usize
}

/// The sizes and weights of the pre-rasterised typeface the bank's second family is taken
/// from: every weight the face is cut in, since a light stroke and a bold one fill a frame
/// differently, at a small and a large raster, since what anti-aliasing does to a glyph
/// drawn a dozen pixels tall is part of that glyph's own shape at that size.
const FACES: &[(FontWeight, RasterHeight)] = &[
    (FontWeight::Light, RasterHeight::Size16),
    (FontWeight::Regular, RasterHeight::Size16),
    (FontWeight::Bold, RasterHeight::Size16),
    (FontWeight::Light, RasterHeight::Size32),
    (FontWeight::Regular, RasterHeight::Size32),
    (FontWeight::Bold, RasterHeight::Size32),
];

/// The weights and pixel sizes the PROPORTIONAL outline face the bank's fourth family is
/// taken from is rasterised at.
///
/// A proportional face sets every letter in the width of its own ink — a narrow `l`, a wide
/// `m` — so its letterforms are not the monospaced families' letterforms squeezed into one
/// cell: in a monospaced cut the narrow letters grow serifs and the wide ones lose their
/// shoulders, which is exactly the ink a comparison against a monospaced template alone
/// reads as another character.
///
/// The REGULAR cut is held at a LADDER of rasters across the range a document's own text is
/// set at, rather than at a few points of it: what anti-aliasing and hinting do to an outline
/// is part of that glyph's shape AT THAT SIZE, so a page set between two held rasters is
/// matched against templates whose counters and stroke weights are a size away from its own —
/// which is what turns a `5` into an `S` and a `B` into an `8`, and what lets the thin middle
/// of a `W` break into two `V`s. The step is about a sixth of the size, which is as close as
/// two rasters of one outline are distinguishable at all. The BOLD cut is held at the rasters
/// where its heavier stroke fills a glyph's counters and changes its shape, which is the small
/// and middling ones, more coarsely: a bold outline at a large raster is the shape the regular
/// templates at that size already carry.
///
/// The ladder reaches down to the rasters a page of SMALL text is set at, where a capital
/// stands half a dozen pixels tall and a counter is one pixel across: at those sizes the
/// rasteriser fills the counters of a `B`, drops the leg of an `R` and closes the terminals of
/// a `C`, so the ink of such a page is the ink of ANOTHER character at every larger raster and
/// is matched for the character it is only against templates cut as small as itself. A page
/// drawn that small and then ENLARGED carries those same shapes with every stroke spread into
/// a ramp pixels wide, so it is matched against the same rasters.
const OUTLINE_FACES: &[(&[u8], f32)] = &[
    (ttf_noto_sans::REGULAR, 10.0),
    (ttf_noto_sans::REGULAR, 11.0),
    (ttf_noto_sans::REGULAR, 12.0),
    (ttf_noto_sans::REGULAR, 14.0),
    (ttf_noto_sans::REGULAR, 16.0),
    (ttf_noto_sans::REGULAR, 18.0),
    (ttf_noto_sans::REGULAR, 20.0),
    (ttf_noto_sans::REGULAR, 22.0),
    (ttf_noto_sans::REGULAR, 24.0),
    (ttf_noto_sans::REGULAR, 26.0),
    (ttf_noto_sans::REGULAR, 28.0),
    (ttf_noto_sans::REGULAR, 32.0),
    (ttf_noto_sans::REGULAR, 36.0),
    (ttf_noto_sans::REGULAR, 42.0),
    (ttf_noto_sans::REGULAR, 48.0),
    (ttf_noto_sans::BOLD, 12.0),
    (ttf_noto_sans::BOLD, 16.0),
    (ttf_noto_sans::BOLD, 20.0),
    (ttf_noto_sans::BOLD, 24.0),
    (ttf_noto_sans::BOLD, 32.0),
];

/// The X11 fixed bitmap faces the bank's third family is taken from: small, middling and
/// large, in regular and in bold, so a page set in a pixel font is matched against glyphs
/// drawn the way that font draws them.
const PIXEL_FACES: &[&MonoFont<'static>] = &[
    &ascii::FONT_4X6,
    &ascii::FONT_5X7,
    &ascii::FONT_6X9,
    &ascii::FONT_6X10,
    &ascii::FONT_6X12,
    &ascii::FONT_6X13,
    &ascii::FONT_6X13_BOLD,
    &ascii::FONT_7X13,
    &ascii::FONT_7X14,
    &ascii::FONT_8X13,
    &ascii::FONT_9X15,
    &ascii::FONT_9X18,
    &ascii::FONT_10X20,
];

/// Where a line of text sets its characters: the row its glyphs stand on and the height of
/// its capitals, in the pixels of whatever it was measured on.
///
/// This is the frame every measurement here is taken in, so one `Line` describes both a line
/// of ink on a submitted page and the line a font sets its own glyphs on.
#[derive(Debug, Clone, Copy)]
pub(super) struct Line {
    /// The y of the row the line's glyphs stand on: the foot of a capital.
    baseline: f32,
    /// How tall the line's capitals are, in pixels. Never zero.
    pub(super) cap: f32,
}

impl Line {
    /// The frame of this line around `centre`: the rectangle of the page a grid measured in
    /// this line covers, as `(left, top, width, height)`.
    fn frame(&self, centre: f32) -> (f32, f32, f32, f32) {
        let width = FRAME_WIDE * self.cap;
        let height = (FRAME_ABOVE + FRAME_BELOW) * self.cap;
        (
            centre - width / 2.0,
            self.baseline - FRAME_ABOVE * self.cap,
            width,
            height,
        )
    }
}

/// The ink of ONE mark: what `coverage` reports inside the mark's own rectangle
/// `x0..=x1` by `y0..=y1`, and nothing outside it.
///
/// A frame reaches a capital's width either side of the mark it is around, so on a line of
/// text it reaches over the marks beside it: without this, the grid a narrow mark fills
/// would be mostly its NEIGHBOURS' ink and it would be named after them. A template is
/// bounded the same way, by the rectangle its own glyph inks.
fn own_ink<'a>(
    coverage: &'a impl Fn(isize, isize) -> f32,
    (x0, x1, y0, y1): (usize, usize, usize, usize),
) -> impl Fn(isize, isize) -> f32 + 'a {
    move |x: isize, y: isize| {
        let inside = (x0 as isize..=x1 as isize).contains(&x)
            && (y0 as isize..=y1 as isize).contains(&y);
        if inside {
            coverage(x, y)
        } else {
            0.0
        }
    }
}

/// One mark measured in the frame of its line: its PROPORTIONS in that frame, and how much
/// ink it puts in each cell of the frame's grid.
struct Mark {
    fine: Grid,
    /// The same grid before it was blurred: the ink exactly where the mark lays it down.
    ///
    /// What the blurred grid cannot see, because the blur is what lets a stroke that lands
    /// half a cell off its template's still meet it: the crossbar of a `t` against the bare
    /// stem of an `l`, the flat side of a `D` against the bowl of an `O`. Two characters
    /// whose blurred grids a mark agrees with equally well are therefore settled on this one
    /// ([`name_mark`]).
    sharp: Grid,
    /// How wide the mark's own ink is, in capital heights.
    width: f32,
    /// How tall it is, in capital heights.
    height: f32,
    /// How far its top stands above its line's baseline, in capital heights.
    top: f32,
    /// How much ink it carries, in capital heights squared.
    mass: f32,
    /// How many SEPARATE strokes its ink falls into, and how many holes they enclose: see
    /// [`shape_of`].
    shape: Shape,
    /// How straight each of its two SIDES runs: see [`sides_of`].
    sides: Sides,
}

/// One measurement of ink on the grid of a frame: the cells, how much ink they hold in all,
/// and how much of it the rows from each row down hold.
///
/// The row totals are what lets a comparison STOP once its answer cannot change: the ink
/// left in the rows it has not reached bounds everything those rows can still contribute, so
/// a template already behind the best one found is dropped where it stands rather than
/// measured to the end ([`Self::best_shifted_above`]).
struct Grid {
    cells: [f32; FINE * FINE],
    /// How much ink each row of the grid holds.
    rows: [f32; FINE],
    /// How much ink the whole grid holds.
    ink: f32,
}

impl Grid {
    /// The grid `cells` hold, with the totals a bounded comparison measures against.
    fn of(cells: [f32; FINE * FINE]) -> Self {
        let ink = cells.iter().sum();
        let mut rows = [0f32; FINE];
        for (row, holds) in rows.iter_mut().enumerate() {
            *holds = cells[row * FINE..(row + 1) * FINE].iter().sum();
        }
        Self { cells, rows, ink }
    }

    /// How much of this grid's ink and `other`'s is the same ink, with `other` moved
    /// `across` cells right and `down` cells down — or any amount at most `need`, once the
    /// rows left cannot carry the total past it.
    ///
    /// Two rows laid against each other share no more ink than the lesser of them holds, so
    /// the rows alone say how much the grids can still share below the row reached. That
    /// bound is taken before a single cell is measured — a shift that cannot reach `need` at
    /// all then costs a row's worth of comparisons rather than a grid's — and again at each
    /// row, so a comparison that has fallen too far behind to matter stops there.
    fn shared_shifted(&self, other: &Self, across: isize, down: isize, need: f32) -> f32 {
        let mut most = [0f32; FINE + 1];
        for row in (0..FINE).rev() {
            let other_row = row as isize + down;
            let theirs = if (0..FINE as isize).contains(&other_row) {
                other.rows[other_row as usize]
            } else {
                0.0
            };
            most[row] = most[row + 1] + self.rows[row].min(theirs);
        }
        if most[0] + BOUND_SLACK <= need {
            return 0.0;
        }
        let mut shared = 0f32;
        for row in 0..FINE {
            let other_row = row as isize + down;
            if (0..FINE as isize).contains(&other_row) {
                let ours = &self.cells[row * FINE..(row + 1) * FINE];
                let theirs =
                    &other.cells[other_row as usize * FINE..(other_row as usize + 1) * FINE];
                let from = (-across).max(0) as usize;
                let to = (FINE as isize - across).clamp(0, FINE as isize) as usize;
                for column in from..to {
                    shared += ours[column].min(theirs[(column as isize + across) as usize]);
                }
            }
            if shared + most[row + 1] + BOUND_SLACK <= need {
                return shared;
            }
        }
        shared
    }

    /// How much of the two grids' ink is the same ink over a ONE-CELL search, as the
    /// Sørensen-Dice coefficient — which is 1 for two grids inked alike and 0 for two that
    /// share no cell — or `floor` where no shift of them agrees better than that.
    ///
    /// The best agreement over a one-cell search, because where a mark sits in its frame is
    /// measured off its line and a line's baseline and capital height are themselves read
    /// off the marks it carries: a stroke the width of a cell, and a mark of a cell or two
    /// altogether — a full stop, a colon, a hyphen — would otherwise miss the glyph it is
    /// drawn as over a fraction of a pixel. Ink shifted out of the frame still counts
    /// against the match, since the denominator is both grids' whole ink.
    ///
    /// `floor` is the agreement the answer has to beat to be worth having exactly: two grids
    /// can share no more than all of the ink of the lesser of them, so one that cannot reach
    /// `floor` on that count alone is answered without measuring a cell, and one that falls
    /// behind part way through is answered without measuring the rest.
    fn best_shifted_above(&self, other: &Self, floor: f32) -> f32 {
        let total = self.ink + other.ink;
        if total <= 0.0 {
            return 0.0;
        }
        if 2.0 * self.ink.min(other.ink) / total <= floor {
            return floor;
        }
        let mut best = floor;
        // The grids as they STAND first, and the eight shifts of them after: a stroke lands
        // where the template lays it far more often than a cell off it, so measuring that
        // one first leaves the others a figure to beat that is usually already the answer.
        for (across, down) in SHIFTS {
            let shared = self.shared_shifted(other, across, down, best * total / 2.0);
            best = best.max(2.0 * shared / total);
        }
        best
    }

    /// The same measure without that search, which is what narrows the shortlist to the
    /// characters worth taking it over.
    fn dice_above(&self, other: &Self, floor: f32) -> f32 {
        let total = self.ink + other.ink;
        if total <= 0.0 {
            return 0.0;
        }
        if 2.0 * self.ink.min(other.ink) / total <= floor {
            return floor;
        }
        let shared = self.shared_shifted(other, 0, 0, floor * total / 2.0);
        floor.max(2.0 * shared / total)
    }
}

/// What a mark's ink is made of, in the counts that survive every size it is drawn at: see
/// [`shape_of`].
#[derive(Debug, Clone, Copy)]
struct Shape {
    strokes: usize,
    holes: usize,
    /// How many of those counters the ink around them closes as a STROKE rather than as the
    /// anti-aliased edges of two strokes the page's rendering ran together ([`HOLE_INK`]).
    firm_holes: usize,
}

impl Shape {
    /// How far this shape stands from `other`'s: a stroke or a hole of difference each, and
    /// HALF a one that `other` has and this shape has not ([`STROKE_LOST`]), as far as the
    /// counts are evidence about which character the ink is at all ([`MOST_SHAPE_APART`]).
    ///
    /// Half, because a page's own rendering takes detail AWAY from the characters it draws and
    /// adds none: a stroke thinner than one pixel of the raster it was drawn on breaks or
    /// vanishes, a counter the size of a pixel fills in, two strokes a pixel apart merge — so
    /// a mark that is one stroke or one counter SHORT of a character is that character as the
    /// page drew it as often as it is another character, while a mark carrying one MORE than a
    /// character has carries ink that character's own strokes do not account for.
    fn apart(&self, other: &Self) -> f32 {
        (self.gained_over(other) + STROKE_LOST * self.lost_against(other)).min(MOST_SHAPE_APART)
    }

    /// How many strokes and counters this shape carries that `other` does not.
    ///
    /// Taken on its own where what is measured is the ink as each character is really drawn
    /// ([`carried_apart_of`]): ink a mark carries that a character is not drawn with is ink
    /// that character cannot account for, whatever the cells the two have in common agree on.
    ///
    /// Only the counters this shape closes as a STROKE count ([`Shape::firm_holes`]). Two
    /// strokes a page's rendering ran together — the tail of a figure that reached its own
    /// bowl, a waist a resampling pinched shut — CLOSE a counter without laying down any ink
    /// the character's own strokes do not account for, and reading such a counter as a counter
    /// of the character names the page's rendering of a character as another character.
    fn gained_over(&self, other: &Self) -> f32 {
        ((self.strokes.saturating_sub(other.strokes)
            + self.firm_holes.saturating_sub(other.holes)) as f32)
            .min(MOST_SHAPE_APART)
    }

    /// How many strokes and counters `other` carries that this shape does not.
    fn lost_against(&self, other: &Self) -> f32 {
        ((other.strokes.saturating_sub(self.strokes) + other.holes.saturating_sub(self.holes))
            as f32)
            .min(MOST_SHAPE_APART)
    }
}

/// How straight the two SIDES of a mark's ink run: see [`sides_of`].
#[derive(Debug, Clone, Copy, Default)]
struct Sides {
    left: f32,
    right: f32,
}

impl Sides {
    /// How far these sides stand from `other`'s: how differently each of the two runs.
    fn apart(&self, other: &Self) -> f32 {
        (self.left - other.left).abs() + (self.right - other.right).abs()
    }
}

impl Mark {
    /// Measure the ink `coverage` reports inside the rectangle `x0..=x1` by `y0..=y1`, in
    /// the frame `line` sets around it.
    fn measure(
        coverage: &impl Fn(isize, isize) -> f32,
        (x0, x1, y0, y1): (usize, usize, usize, usize),
        line: Line,
    ) -> Self {
        let own = own_ink(coverage, (x0, x1, y0, y1));
        let centre = (x0 + x1 + 1) as f32 / 2.0;
        let mut fine = [0f32; FINE * FINE];
        sample(&own, centre, line, FINE, &mut fine);
        let sharp = fine;
        blur(FINE, &mut fine);
        // The proportions are measured off the PIXELS rather than off the grid: a grid cell
        // covers a tenth of a capital height, and rounding a mark's extent to whole cells
        // of it would leave two marks of the same proportions a cell apart as often as not.
        //
        // How much ink a mark carries is a mean over its own rectangle, so a mark larger
        // than [`MAX_MARK_SAMPLES`] on a side is measured at one pixel in every few
        // ([`stride_over`]): what the mean is taken over is bounded, and the pixels of a
        // mark of any ordinary size are every one of them.
        let (stride_x, stride_y) = (
            stride_over((x1 + 1 - x0) as f32, MAX_MARK_SAMPLES),
            stride_over((y1 + 1 - y0) as f32, MAX_MARK_SAMPLES),
        );
        let mut ink = 0f32;
        for y in (y0..=y1).step_by(stride_y) {
            for x in (x0..=x1).step_by(stride_x) {
                ink += stroke(coverage(x as isize, y as isize));
            }
        }
        let sampled = (stride_x * stride_y) as f32;
        Self {
            sharp: Grid::of(sharp),
            // Saturating: a mark is the rectangle its own ink occupies, so the narrowest and
            // the shortest one there can be is a single pixel.
            width: (x1.saturating_sub(x0) + 1) as f32 / line.cap,
            height: (y1.saturating_sub(y0) + 1) as f32 / line.cap,
            top: (line.baseline - y0 as f32) / line.cap,
            mass: ink * sampled / (line.cap * line.cap),
            shape: shape_of(coverage, (x0, x1, y0, y1)),
            sides: sides_of(coverage, (x0, x1, y0, y1), line.cap),
            fine: Grid::of(fine),
        }
    }

    /// How far this mark's PROPORTIONS are from `other`'s: how wide and how tall each is,
    /// where each stands against its line's baseline, and how much ink each carries.
    ///
    /// What the comparison starts from, because a mark's proportions survive every size it
    /// is drawn at and no amount of blur can confuse a stem with a bowl: the characters
    /// whose proportions are nothing like a mark's need not be compared with it cell by
    /// cell at all. The ink counts for least of the four, since how much of it a stroke
    /// lays down is the weight the page was drawn at rather than the character it draws.
    fn proportion_distance(&self, other: &Self) -> f32 {
        (self.width - other.width).abs()
            + (self.height - other.height).abs()
            + 0.7 * (self.top - other.top).abs()
            + 0.3 * (self.mass - other.mass).abs()
    }

    /// How much of this mark's ink and `other`'s is the same ink, on the grid of their
    /// frames, or `floor` where they share no more of it than that
    /// ([`Grid::best_shifted_above`]).
    fn agreement_above(&self, other: &Self, floor: f32) -> f32 {
        self.fine.best_shifted_above(&other.fine, floor)
    }

    /// How much of this mark's ink and `other`'s is the same ink over the grids BEFORE they
    /// were blurred and WHERE THEY STAND, or at most `floor`.
    ///
    /// What the blur and the one-cell search hide between them, since what they are for is to
    /// let a stroke that lands half a cell off its template's still meet it: the crossbar of a
    /// `t` beside the bare stem of an `l`, the flat side of a `D` beside the bowl of an `O`,
    /// the one counter of a `6` beside the two of an `8`. Two characters whose blurred grids a
    /// mark agrees with equally are told apart on this ([`sharp_against`], [`settled`]).
    fn standing_agreement_above(&self, other: &Self, floor: f32) -> f32 {
        self.sharp.dice_above(&other.sharp, floor)
    }

    /// The same measure over the BLURRED grids: what narrows the shortlist to the characters
    /// worth taking the one-cell search over.
    fn unshifted_agreement_above(&self, other: &Self, floor: f32) -> f32 {
        self.fine.dice_above(&other.fine, floor)
    }

    /// How far this mark's ink stands from `other`'s in what it is MADE of: see
    /// [`shape_of`].
    fn shape_apart(&self, other: &Self) -> f32 {
        self.shape.apart(&other.shape)
    }

    /// How far this mark's ink stands from `other`'s in how straight its two SIDES run: see
    /// [`sides_of`].
    fn sides_apart(&self, other: &Self) -> f32 {
        self.sides.apart(&other.sides)
    }

    /// How far this mark stands from `other` in WHERE IT STANDS on its line: how tall each
    /// is and how far the top of each reaches above the baseline, in capital heights.
    ///
    /// Both measured off the pixels rather than off the grid, and both in the frame of the
    /// line that sets them, so the two numbers say the same thing about a mark of a page and
    /// about a template: how much of the band between a descender's foot and an ascender's
    /// top that character's own ink fills, and where in that band it sits. It is what a
    /// capital and the small letter of the same shape — a `W` and a `w`, an `S` and an `s` —
    /// differ by and nothing else does, and the grid cannot be asked for it: a cell of the
    /// frame is a tenth of a capital, the blur spreads every stroke over its neighbours and
    /// the one-cell search slides the whole template, which between them cover the very
    /// difference these two numbers measure.
    fn stands_apart(&self, other: &Self) -> f32 {
        (self.height - other.height).abs() + (self.top - other.top).abs()
    }

    /// Whether this mark's ink is nothing but a STEM: one upright stroke, no counter inside
    /// it, narrow against its own height ([`STEM_WIDTH`]) and as wide in every row of the
    /// grid as in every other ([`STEM_CELLS`]).
    ///
    /// WHICH character such ink is cannot be read off it at all: a face draws its capital i,
    /// its small l, its figure one and its bar as the same bar but for a serif, a tail or a
    /// flag, and at the size a page is set at — where a stem is a stroke or two across and
    /// its edges are anti-aliased — the templates of all four meet such a mark about equally.
    /// What settles it is the word the mark stands in ([`super::settle_stems`]), so the
    /// reading is left OPEN for that.
    ///
    /// The ROWS are what tells a bar from the characters a face draws with a stem and one
    /// stroke more: the serifs of a capital i, the foot of a small l, the flag of a figure
    /// one, the bar of a `T`, the arm of an `L` and the hook of a `J` all ink a row or two of
    /// the grid much wider than the rest, and each of those strokes is what says which
    /// character the mark is. Measured on the grid rather than in pixels, so the same ink
    /// drawn at any size is the same measurement.
    fn is_bare_stem(&self) -> bool {
        if self.shape.strokes != 1 || self.shape.holes != 0 || self.width > STEM_WIDTH * self.height
        {
            return false;
        }
        let peak = self.sharp.cells.iter().copied().fold(0.0f32, f32::max);
        if peak <= 0.0 {
            return false;
        }
        let floor = STEM_CELL_INK * peak;
        let (mut widest, mut narrowest) = (0usize, usize::MAX);
        for row in 0..FINE {
            let inked = self.sharp.cells[row * FINE..(row + 1) * FINE]
                .iter()
                .filter(|ink| **ink >= floor)
                .count();
            if inked == 0 {
                continue;
            }
            widest = widest.max(inked);
            narrowest = narrowest.min(inked);
        }
        narrowest != usize::MAX && widest <= STEM_CELLS && widest <= narrowest + 1
    }
}

/// Resample the ink `coverage` reports into a `grid` x `grid` measurement of the frame
/// `line` sets around `centre`.
///
/// Each cell holds the ink of the rectangle of the page it covers, by AREA: a pixel counts
/// for the part of the cell it covers, and no more. That is what makes a glyph drawn large
/// and the same glyph drawn a dozen pixels tall fill the grid alike — one cell of the grid
/// is a fraction of a pixel of the one and several pixels of the other, and the edge of a
/// stroke lands part way into a cell either way.
///
/// Each pixel counts for its ink past the floor that tells ink from ground ([`stroke`]),
/// which is what keeps the two comparable at the sizes they are drawn at: anti-aliasing
/// leaves a stroke a halo a pixel or so wide whatever the glyph's size, so on a glyph drawn
/// small that halo is a large part of the ink and on one drawn large a small part, and
/// taking it at face value would read the small one as the bolder letter — its counters
/// filled, its strokes run together.
///
/// A cell wider or taller than [`MAX_CELL_SAMPLES`] pixels is measured at one pixel in every
/// few of it ([`stride_over`]), each standing for the pixels it starts: the cell's mean is
/// then taken over a bounded number of them whatever the page's own size, and a cell of the
/// size a page's glyphs set — a fraction of a capital height — is measured pixel by pixel as
/// before.
fn sample(
    coverage: &impl Fn(isize, isize) -> f32,
    centre: f32,
    line: Line,
    grid: usize,
    out: &mut [f32],
) {
    let (left, top, width, height) = line.frame(centre);
    let step_x = width / grid as f32;
    let step_y = height / grid as f32;
    let stride_x = stride_over(step_x, MAX_CELL_SAMPLES);
    let stride_y = stride_over(step_y, MAX_CELL_SAMPLES);
    // How much of `from..to` the pixels at `at..at + stride` cover, where a pixel covers the
    // square `at..at + 1` of the page.
    let share = |at: isize, stride: usize, from: f32, to: f32| {
        let start = (at as f32).max(from);
        let end = ((at + stride as isize) as f32).min(to);
        (end - start).max(0.0)
    };
    for row in 0..grid {
        let from_y = top + row as f32 * step_y;
        let to_y = from_y + step_y;
        for column in 0..grid {
            let from_x = left + column as f32 * step_x;
            let to_x = from_x + step_x;
            let mut total = 0f32;
            let mut y = from_y.floor() as isize;
            while y < to_y.ceil() as isize {
                let down = share(y, stride_y, from_y, to_y);
                if down <= 0.0 {
                    y += stride_y as isize;
                    continue;
                }
                let mut x = from_x.floor() as isize;
                while x < to_x.ceil() as isize {
                    let across = share(x, stride_x, from_x, to_x);
                    if across > 0.0 {
                        total += down * across * stroke(coverage(x, y));
                    }
                    x += stride_x as isize;
                }
                y += stride_y as isize;
            }
            out[row * grid + column] = total / (step_x * step_y);
        }
    }
}

/// How much of a pixel's ink is a STROKE's rather than the halo anti-aliasing leaves around
/// one: its ink past the floor that tells a page's ink from its ground, rescaled so a solid
/// stroke is still a whole pixel of ink.
fn stroke(ink: f32) -> f32 {
    ((ink - super::INK_FLOOR) / (1.0 - super::INK_FLOOR)).clamp(0.0, 1.0)
}

/// What the ink inside `x0..=x1` by `y0..=y1` is made of, as the two counts that survive
/// every size a glyph is drawn at: how many SEPARATE STROKES it falls into, and how many
/// HOLES those strokes enclose.
///
/// A character is drawn in a known number of each — one stroke for most letters, two for the
/// ones a face draws with a dot or a pair of bars (`i`, `j`, `:`, `=`, `?`), three for a `%`;
/// no hole in a `C` or a `7`, one in a `6`, a `9`, a `P` or an `A`, two in an `8` or a `B` —
/// so a mark that is one unbroken stroke around one counter is not the character a face
/// draws in two of either, whatever the two grids agree on cell by cell. That is what a grid
/// blurred a cell wide cannot see: the counter of a `6` and the two of an `8` are the same
/// ink everywhere but where the one closes.
///
/// Both counts are taken the same way on both sides of the comparison, off the pixels of the
/// mark and of the template, over the eight neighbours of an inked pixel so a stroke drawn
/// at a diagonal counts once, and over the four of a blank one so two counters that touch at
/// a corner stay two. A hole is ground the mark encloses, so ground that reaches the edge of
/// the mark's own box is not one. What a page's own ink gives is evidence rather than a rule:
/// a stroke that merged with its neighbour at the size the page was drawn at, a counter that
/// filled in, or a stroke that broke, costs its character a little ([`SHAPE_APART`]) instead
/// of ruling it out.
///
/// The counters are counted TWICE: once wherever ink tells from ground, which is every counter
/// the ink encloses, and once over the ink that is a STROKE rather than the halo one leaves
/// ([`HOLE_INK`]) — the counters that are the character's OWN ([`Shape::firm_holes`]). What the
/// second count is for is the ground two strokes close as they merge, which a page's own
/// rendering leaves wherever a character's strokes run close: that ground is enclosed, and it is
/// no counter of the character the ink draws (see [`Shape::gained_over`]).
///
/// The scan is over at most [`MAX_MARK_SAMPLES`] pixels on a side ([`stride_over`]), as the
/// mark's own ink is, so a mark the size of a page costs no more to count than a character
/// does.
fn shape_of(
    coverage: &impl Fn(isize, isize) -> f32,
    (x0, x1, y0, y1): (usize, usize, usize, usize),
) -> Shape {
    let (stride_x, stride_y) = (
        stride_over((x1 + 1 - x0) as f32, MAX_MARK_SAMPLES),
        stride_over((y1 + 1 - y0) as f32, MAX_MARK_SAMPLES),
    );
    let columns: Vec<usize> = (x0..=x1).step_by(stride_x).collect();
    let rows: Vec<usize> = (y0..=y1).step_by(stride_y).collect();
    let (wide, deep) = (columns.len(), rows.len());
    let ink_at = |x: usize, y: usize| coverage(x as isize, y as isize);
    // The most ink any pixel of this mark carries, which is what the ink around a counter is
    // measured against: a page drawn at any ordinary size carries no solid stroke at all, so a
    // stroke of ITS OWN ink is the measure rather than a share of a whole pixel.
    let peak = rows
        .iter()
        .flat_map(|y| columns.iter().map(move |x| stroke(ink_at(*x, *y))))
        .fold(0.0f32, f32::max);
    let inked_at = |floor: &dyn Fn(usize, usize) -> bool| -> Vec<bool> {
        rows.iter()
            .flat_map(|y| columns.iter().map(move |x| floor(*x, *y)))
            .collect()
    };
    // The STROKES and the COUNTERS are counted wherever ink tells from ground: a stroke is ink
    // the page carries and a counter is ground its strokes enclose, however thin the rendering
    // left either.
    let (strokes, holes) = regions_of(
        &inked_at(&|x, y| ink_at(x, y) >= super::INK_FLOOR),
        (wide, deep),
    );
    // And the counters whose ink is a STROKE rather than the halo one leaves ([`HOLE_INK`]):
    // ground closed only where the edges of two strokes the rendering ran together meet is no
    // counter of the character this mark draws (see [`Shape::gained_over`]).
    let firm = regions_of(
        &inked_at(&|x, y| stroke(ink_at(x, y)) >= HOLE_INK * peak),
        (wide, deep),
    )
    .1;
    Shape {
        strokes,
        holes,
        firm_holes: firm.min(holes),
    }
}

/// How many separate regions of INK a `wide` by `deep` grid of inked cells falls into, and how
/// many regions of GROUND those regions enclose.
///
/// Both counted over the eight neighbours of an inked cell so a stroke drawn at a diagonal
/// counts once, and over the four of a blank one so two counters that touch at a corner stay
/// two. A hole is ground the mark encloses, so ground that reaches the edge of the mark's own
/// box is not one.
fn regions_of(inked: &[bool], (wide, deep): (usize, usize)) -> (usize, usize) {
    let mut taken = vec![false; inked.len()];
    let mut strokes = 0usize;
    let mut holes = 0usize;
    let mut reached: Vec<(usize, usize)> = Vec::new();
    for row in 0..deep {
        for column in 0..wide {
            if taken[row * wide + column] {
                continue;
            }
            // A region of ink is a stroke; a region of ground is a hole, unless it reaches
            // the edge of the mark's box, where it is the ground around the mark instead.
            let ink = inked[row * wide + column];
            let mut edge = false;
            taken[row * wide + column] = true;
            reached.push((column, row));
            let steps: &[(i32, i32)] = if ink {
                &[
                    (-1, -1),
                    (-1, 0),
                    (-1, 1),
                    (0, -1),
                    (0, 1),
                    (1, -1),
                    (1, 0),
                    (1, 1),
                ]
            } else {
                &[(-1, 0), (0, -1), (0, 1), (1, 0)]
            };
            while let Some((at_column, at_row)) = reached.pop() {
                edge = edge
                    || at_column == 0
                    || at_row == 0
                    || at_column + 1 == wide
                    || at_row + 1 == deep;
                for (step_row, step_column) in steps {
                    let next_column = at_column as i32 + step_column;
                    let next_row = at_row as i32 + step_row;
                    if next_column < 0
                        || next_row < 0
                        || next_column >= wide as i32
                        || next_row >= deep as i32
                    {
                        continue;
                    }
                    let cell = next_row as usize * wide + next_column as usize;
                    if inked[cell] == ink && !taken[cell] {
                        taken[cell] = true;
                        reached.push((next_column as usize, next_row as usize));
                    }
                }
            }
            match (ink, edge) {
                (true, _) => strokes += 1,
                (false, false) => holes += 1,
                (false, true) => {}
            }
        }
    }
    (strokes, holes)
}

/// How straight the two SIDES of one mark's ink run: how far the FIRST inked pixel of a row
/// strays, in CAPITAL HEIGHTS, over the rows that carry ink, and the same measure for the LAST
/// inked pixel of each row, each as far as a side is measured as straying at all
/// ([`MOST_STRAY`]). Zero for a side that runs straight down.
///
/// What the grids cannot be asked for, because the blur spreads every stroke over the cells
/// beside it and the one-cell search slides the whole template: the FLAT SIDE of a letterform.
/// A face draws the side of a `B`, a `D`, a `P` or an `E` as one stem standing the whole height
/// of the letter, so the first inked pixel of every row of it stands in the same column; the
/// bowl of an `8`, an `O`, a `C` or an `S` turns away from that column at the top and at the
/// foot, so the first inked pixel of its rows strays across a good part of a capital. It is
/// what tells a `B` from an `8` and a `D` from an `O`, and the counts of [`shape_of`] say
/// nothing about it: both of each pair are one stroke around the same number of counters.
///
/// In capital heights, as every other measurement a mark carries outside the grid is
/// ([`Mark::stands_apart`]) — never as a share of the mark's OWN width, where one pixel of a
/// stem two pixels across would stand for half a letterform.
///
/// Measured off the PIXELS, and against each row's own ink rather than against a fixed level
/// ([`SIDE_INK`]), so the same letterform drawn crisply and drawn soft measures alike; a row
/// carrying nothing but the anti-aliased edge of the stroke above it carries no side at all.
/// The spread is taken between quantiles rather than between the extremes ([`SIDE_ROWS`]), so
/// one row the page's own rendering moved — a terminal the anti-aliasing rounded off, the foot
/// of a thin stroke that fell under the floor — does not stand for a whole side. Bounded the way
/// the rest of a mark's own measurements are: a mark of any ordinary size is measured pixel by
/// pixel and one as large as a page at one pixel in every few ([`MAX_MARK_SAMPLES`]).
fn sides_of(
    coverage: &impl Fn(isize, isize) -> f32,
    (x0, x1, y0, y1): (usize, usize, usize, usize),
    cap: f32,
) -> Sides {
    let (stride_x, stride_y) = (
        stride_over((x1 + 1 - x0) as f32, MAX_MARK_SAMPLES),
        stride_over((y1 + 1 - y0) as f32, MAX_MARK_SAMPLES),
    );
    let mut peak = 0f32;
    for y in (y0..=y1).step_by(stride_y) {
        for x in (x0..=x1).step_by(stride_x) {
            peak = peak.max(stroke(coverage(x as isize, y as isize)));
        }
    }
    if peak <= 0.0 {
        return Sides::default();
    }
    let floor = SIDE_INK * peak;
    let mut lefts: Vec<f32> = Vec::new();
    let mut rights: Vec<f32> = Vec::new();
    for y in (y0..=y1).step_by(stride_y) {
        let mut first: Option<usize> = None;
        let mut last: Option<usize> = None;
        for x in (x0..=x1).step_by(stride_x) {
            if stroke(coverage(x as isize, y as isize)) >= floor {
                first = first.or(Some(x));
                last = Some(x);
            }
        }
        let (Some(first), Some(last)) = (first, last) else {
            continue;
        };
        lefts.push(first.saturating_sub(x0) as f32 / cap);
        rights.push(x1.saturating_sub(last) as f32 / cap);
    }
    Sides {
        left: spread_of(&mut lefts),
        right: spread_of(&mut rights),
    }
}

/// How far the offsets `held` spread, with the ends left out: the span between their
/// [`SIDE_ROWS`] and `1 - SIDE_ROWS` quantiles, at most [`MOST_STRAY`], and zero for no
/// offsets at all.
fn spread_of(held: &mut [f32]) -> f32 {
    if held.is_empty() {
        return 0.0;
    }
    held.sort_unstable_by(f32::total_cmp);
    let last = held.len() - 1;
    let at = |share: f32| -> f32 {
        let place = (share * last as f32).round() as usize;
        held[place.min(last)]
    };
    (at(1.0 - SIDE_ROWS) - at(SIDE_ROWS)).clamp(0.0, MOST_STRAY)
}

/// Spread each cell's ink over its neighbours, so a stroke that lands a cell off the
/// template's still meets it.
fn blur(grid: usize, cells: &mut [f32]) {
    let source = cells.to_vec();
    let share = (1.0 - BLUR_CENTRE) / 8.0;
    for row in 0..grid {
        for column in 0..grid {
            let mut total = BLUR_CENTRE * source[row * grid + column];
            for (dy, dx) in [
                (-1i32, -1i32),
                (-1, 0),
                (-1, 1),
                (0, -1),
                (0, 1),
                (1, -1),
                (1, 0),
                (1, 1),
            ] {
                let y = row as i32 + dy;
                let x = column as i32 + dx;
                if y < 0 || x < 0 || y >= grid as i32 || x >= grid as i32 {
                    continue;
                }
                total += share * source[y as usize * grid + x as usize];
            }
            cells[row * grid + column] = total;
        }
    }
}

/// One character of the bank: the same character as each of the bank's faces draws it,
/// measured exactly as a mark of a page is.
struct Glyph {
    ch: char,
    faces: Vec<Cut>,
}

/// One character as ONE FACE of the bank cuts it: the glyph, measured in the frame of its own
/// font's line, and which face of the bank that is.
///
/// The face is carried because a page's text is set in ONE of them: a character's own closest
/// face says what the ink of that character looks like, and the face the characters of a LINE
/// agree on says what the line is set in ([`super::settle_faces`]). A character no face draws
/// is simply absent from that character's list, so the number has to be recorded rather than
/// taken from the position in it.
struct Cut {
    face: usize,
    ink: Mark,
}

/// Every character the bank holds, with its faces, built once.
///
/// Grouped by CHARACTER rather than by face because that is how the comparison narrows: the
/// coarse pass asks each character for its closest face, and the fine pass then measures
/// every face of the characters it shortlisted.
fn bank() -> &'static [Glyph] {
    static BANK: OnceLock<Vec<Glyph>> = OnceLock::new();
    BANK.get_or_init(|| {
        let bitmap = bitmap_face();
        let faces: Vec<Box<dyn Fn(char) -> Option<Mark>>> = FACES
            .iter()
            .map(|(weight, height)| rastered_face(*weight, *height))
            .chain(PIXEL_FACES.iter().map(|font| pixel_face(font)))
            .chain(
                OUTLINE_FACES
                    .iter()
                    .map(|(face, size)| outline_face(face, *size)),
            )
            .collect();
        (b'!'..=b'~')
            .filter_map(|code| {
                let ch = code as char;
                let faces: Vec<Cut> = std::iter::once(bitmap(ch))
                    .chain(faces.iter().map(|face| face(ch)))
                    .enumerate()
                    .filter_map(|(face, ink)| ink.map(|ink| Cut { face, ink }))
                    .collect();
                (!faces.is_empty()).then_some(Glyph { ch, faces })
            })
            .collect()
    })
}

/// The bbox of the ink `coverage` reports inside `width` by `height`, or `None` when it
/// reports none: `(x0, x1, y0, y1)`, each bound a pixel that carries ink.
fn extent(
    coverage: &impl Fn(isize, isize) -> f32,
    width: usize,
    height: usize,
) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut x1, mut y0, mut y1) = (width, 0usize, height, 0usize);
    for y in 0..height {
        for x in 0..width {
            if coverage(x as isize, y as isize) >= EXTENT_FLOOR {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    (x0 <= x1 && y0 <= y1).then_some((x0, x1, y0, y1))
}

/// The line a font sets its glyphs on, measured off the capital it draws for `coverage`:
/// the row that letter stands on, and how tall it is.
fn font_line(coverage: &impl Fn(isize, isize) -> f32, width: usize, height: usize) -> Option<Line> {
    let (_, _, y0, y1) = extent(coverage, width, height)?;
    Some(Line {
        baseline: (y1 + 1) as f32,
        cap: (y1 + 1 - y0) as f32,
    })
}

/// How the embedded 8x8 bitmap font draws one character, measured in the frame of its own
/// line.
///
/// `font8x8::legacy::BASIC_LEGACY` is the public-domain 8x8 bitmap font: one byte per row of
/// a glyph's cell, bit 0 the leftmost pixel.
fn bitmap_face() -> impl Fn(char) -> Option<Mark> {
    let rows_of = |ch: char| font8x8::legacy::BASIC_LEGACY.get(ch as usize).copied();
    let coverage = |rows: [u8; FONT_CELL]| {
        move |x: isize, y: isize| {
            let cell = 0..FONT_CELL as isize;
            if cell.contains(&x) && cell.contains(&y) && rows[y as usize] & (1 << x) != 0 {
                1.0
            } else {
                0.0
            }
        }
    };
    let line = rows_of('H').and_then(|rows| font_line(&coverage(rows), FONT_CELL, FONT_CELL));
    move |ch: char| {
        let line = line?;
        let ink = coverage(rows_of(ch)?);
        let own = extent(&ink, FONT_CELL, FONT_CELL)?;
        let mark = Mark::measure(&ink, own, line);
        Some(mark)
    }
}

/// How one size and weight of the pre-rasterised sans-serif face draws one character,
/// measured in the frame of its own line.
///
/// `noto_sans_mono_bitmap` holds that face's printable ASCII glyphs already rasterised: one
/// byte of ink per pixel, every glyph of one size set on the same line.
fn rastered_face(weight: FontWeight, height: RasterHeight) -> Box<dyn Fn(char) -> Option<Mark>> {
    let measured = move |ch: char| {
        let raster = get_raster(ch, weight, height)?;
        let (width, rows) = (raster.width(), raster.height());
        let pixels = raster.pixels();
        let coverage = move |x: isize, y: isize| {
            if x < 0 || y < 0 || x >= width as isize || y >= rows as isize {
                return 0.0;
            }
            pixels
                .get(y as usize * width + x as usize)
                .map_or(0.0, |ink| f32::from(*ink) / 255.0)
        };
        Some((coverage, width, rows))
    };
    let line = measured('H').and_then(|(ink, width, rows)| font_line(&ink, width, rows));
    Box::new(move |ch: char| {
        let line = line?;
        let (ink, width, rows) = measured(ch)?;
        let own = extent(&ink, width, rows)?;
        let mark = Mark::measure(&ink, own, line);
        Some(mark)
    })
}

/// How one of the X11 fixed bitmap faces draws one character, measured in the frame of its
/// own line.
///
/// `embedded_graphics::mono_font` holds those faces as a sprite sheet of one bit per pixel:
/// the glyphs of a face side by side, as many to a row as its image is wide, each in a cell
/// of the face's own character size, and `GlyphMapping` says which cell a character is in.
///
/// They are in the bank because a page drawn a dozen pixels to the line is set in a face
/// like these — a few strokes wide, every stroke one pixel — and not in an outline face
/// scaled down, so nothing else here is shaped like one.
fn pixel_face(font: &'static MonoFont<'static>) -> Box<dyn Fn(char) -> Option<Mark>> {
    let cell = font.character_size;
    let sheet = Sheet::of(&font.image);
    let per_row = (sheet.width / cell.width.max(1) as usize).max(1);
    let coverage = move |ch: char| {
        let index = font.glyph_mapping.index(ch);
        let left = (index % per_row) * cell.width as usize;
        let top = (index / per_row) * cell.height as usize;
        let sheet = sheet.clone();
        move |x: isize, y: isize| {
            let inside = x >= 0 && y >= 0 && x < cell.width as isize && y < cell.height as isize;
            if inside && sheet.lit(left + x as usize, top + y as usize) {
                1.0
            } else {
                0.0
            }
        }
    };
    let width = cell.width as usize;
    let height = cell.height as usize;
    let line = font_line(&coverage('H'), width, height);
    Box::new(move |ch: char| {
        let line = line?;
        let ink = coverage(ch);
        let own = extent(&ink, width, height)?;
        let mark = Mark::measure(&ink, own, line);
        Some(mark)
    })
}

/// How one weight and pixel size of the PROPORTIONAL outline face draws one character,
/// measured in the frame of its own line.
///
/// The face is an outline rather than a bitmap, so each glyph is rasterised here at the size
/// asked for: `fontdue` hands back one byte of ink per pixel of the glyph's own ink box,
/// with the metrics that place that box against the line's baseline. Every glyph of one
/// size is therefore measured on ONE line, exactly as the bitmap families' are.
///
/// A face this emulator cannot parse contributes no template rather than a wrong one.
fn outline_face(bytes: &'static [u8], size: f32) -> Box<dyn Fn(char) -> Option<Mark>> {
    let settings = fontdue::FontSettings {
        scale: size,
        ..fontdue::FontSettings::default()
    };
    let Ok(font) = fontdue::Font::from_bytes(bytes, settings) else {
        return Box::new(|_| None);
    };
    let ascent = font
        .horizontal_line_metrics(size)
        .map_or(size, |line| line.ascent);
    // Where the foot of a capital falls in the frame below, and the room left above it for
    // an accent and below it for a descender: a glyph's own raster is placed against this,
    // so two glyphs of one face stand on the same row whatever each inks.
    let pad = size.ceil().max(1.0) as isize;
    let baseline = pad + ascent.round() as isize;
    let placed = move |ch: char| {
        let (metrics, bitmap) = font.rasterize(ch, size);
        if metrics.width == 0 || metrics.height == 0 {
            return None;
        }
        let (width, height) = (metrics.width, metrics.height);
        // `ymin` is how far the foot of the glyph's ink box stands above the baseline, so
        // its top row is that much more than its own height above it.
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
    let line = placed('H').and_then(|(ink, width, rows)| font_line(&ink, width, rows));
    Box::new(move |ch: char| {
        let line = line?;
        let (ink, width, rows) = placed(ch)?;
        let own = extent(&ink, width, rows)?;
        Some(Mark::measure(&ink, own, line))
    })
}

/// One face's glyph sheet, as the pixels it is drawn from.
///
/// `ImageRaw` keeps its bits to itself and offers them by DRAWING them, so the sheet is
/// drawn once per face into this, which is the smallest draw target there is: it records
/// which of its pixels were turned on.
#[derive(Clone)]
struct Sheet {
    width: usize,
    height: usize,
    lit: std::rc::Rc<Vec<bool>>,
}

impl Sheet {
    fn of(image: &ImageRaw<'static, BinaryColor>) -> Self {
        let size = image.size();
        let mut drawn = Drawn {
            width: size.width as usize,
            height: size.height as usize,
            lit: vec![false; (size.width * size.height) as usize],
        };
        // `Infallible`: the target below cannot fail, so this cannot.
        let _ = image.draw(&mut drawn);
        Self {
            width: drawn.width,
            height: drawn.height,
            lit: std::rc::Rc::new(drawn.lit),
        }
    }

    fn lit(&self, x: usize, y: usize) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        self.lit.get(y * self.width + x).copied().unwrap_or(false)
    }
}

/// The draw target [`Sheet`] collects a face's glyph sheet with.
struct Drawn {
    width: usize,
    height: usize,
    lit: Vec<bool>,
}

impl Dimensions for Drawn {
    fn bounding_box(&self) -> Rectangle {
        Rectangle::new(
            Point::zero(),
            Size::new(self.width as u32, self.height as u32),
        )
    }
}

impl DrawTarget for Drawn {
    type Color = BinaryColor;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(point, colour) in pixels {
            if point.x < 0 || point.y < 0 {
                continue;
            }
            let (x, y) = (point.x as usize, point.y as usize);
            if x >= self.width || y >= self.height {
                continue;
            }
            self.lit[y * self.width + x] = colour.is_on();
        }
        Ok(())
    }
}

/// How wide the widest character the bank holds a template for stands, in the capital
/// heights of the line that sets it.
///
/// Measured off the bank itself rather than fixed in advance: a proportional face sets a
/// capital W a third wider than the capitals it stands beside, so a ceiling below that
/// would refuse the widest letters of the very faces this recogniser is asked to name. It
/// is therefore the hard bound on what one character can measure — ink wider than this is
/// more than one — and never a reason to refuse a character the bank could have named.
pub(super) fn widest_glyph() -> f32 {
    static WIDEST: OnceLock<f32> = OnceLock::new();
    *WIDEST.get_or_init(|| {
        bank()
            .iter()
            .flat_map(|held| held.faces.iter())
            .map(|cut| cut.ink.width)
            .fold(1.0, f32::max)
    })
}

/// How wide the face that named a mark cuts the character it named it, in the capital heights
/// of the line that face sets: `None` where no face of the bank named the mark, or where the
/// character it was named has no cut in that face.
///
/// What it is FOR: a face sets each of its characters in the width of that character's own
/// ink, so ink much wider than the cut it was named from is not one drawing of that character
/// — it is the ink of more than one, which two letters set tight leave ([`super::settle`]).
pub(super) fn cut_of_width(named: &Named) -> Option<f32> {
    let face = named.face?;
    bank()
        .iter()
        .find(|glyph| glyph.ch == named.ch)?
        .faces
        .iter()
        .find(|cut| cut.face == face)
        .map(|cut| cut.ink.width)
}

/// The character the mark `glyph` of a page is drawn with, and how well its ink agreed with
/// that character's, or `None` when no glyph's ink is this mark's.
///
/// The comparison narrows in three steps, each over fewer characters than the one before,
/// because the bank holds every character in every face. Every step ranks CHARACTERS, each
/// by its own closest face, so one character drawn in several faces cannot take several
/// places on a shortlist and crowd the right answer off it:
///
/// 1. the PROPORTIONS of the mark against each character's, over the whole bank, which
///    costs four numbers per face and shortlists the [`SHORTLIST`] closest characters;
/// 2. the grids themselves, cell against cell, over every face of those characters, which
///    keeps the [`CLOSE_LOOK`] closest;
/// 3. the grids again with the one-cell search of [`Mark::agreement_above`], which settles the
///    answer.
pub(super) fn recognise(ink: &Ink, glyph: &GlyphBox, line: Line) -> Option<Named> {
    recognise_region(ink, *glyph, line, &|_, _| true)
}

/// The same, for a mark that is one CONNECTED region of a run's ink: `own` says which
/// pixels of the mark's rectangle its own strokes reach, so the ink of a mark whose box
/// overlaps this one's is not measured as part of it.
pub(super) fn recognise_region(
    ink: &Ink,
    glyph: GlyphBox,
    line: Line,
    own: &dyn Fn(isize, isize) -> bool,
) -> Option<Named> {
    measured(ink, glyph, line, own).as_ref().and_then(name_mark)
}

/// The character the mark `glyph` is drawn with IN ONE FACE of the bank, measured exactly as
/// [`recognise`] measures it, together with how well that same face draws `named` — the
/// character the whole bank named this mark.
///
/// The two are measured in the ONE face so that they can be weighed against each other at
/// all: what the line this mark stands on is set in then decides the reading, rather than
/// whichever face of the bank happens to fit the ink ([`super::settle_faces`]).
pub(super) fn recognise_in_face(
    ink: &Ink,
    glyph: &GlyphBox,
    line: Line,
    face: usize,
    named: char,
) -> Option<InFace> {
    let mark = measured(ink, *glyph, line, &|_, _| true)?;
    let found = name_mark_in_face(&mark, face)?;
    let held = bank()
        .iter()
        .find(|glyph| glyph.ch == named)
        .map_or(0.0, |glyph| agreed_in_face(&mark, glyph, face, 0.0));
    Some(InFace { named: found, held })
}

/// What ONE face of the bank makes of a mark: the character of that face its ink agrees with,
/// and how well the same face's cut of the character the WHOLE bank named it agrees with it.
#[derive(Debug, Clone, Copy)]
pub(super) struct InFace {
    pub(super) named: Named,
    pub(super) held: f32,
}

/// The mark `glyph` of a page, measured in the frame of its line: `own` says which pixels of
/// its rectangle its own strokes reach, so the ink of a mark whose box overlaps this one's is
/// not measured as part of it.
fn measured(
    ink: &Ink,
    glyph: GlyphBox,
    line: Line,
    own: &dyn Fn(isize, isize) -> bool,
) -> Option<Mark> {
    if line.cap < 1.0 {
        return None;
    }
    let page = |x: isize, y: isize| {
        if own(x, y) {
            ink.coverage(x, y)
        } else {
            0.0
        }
    };
    Some(Mark::measure(
        &page,
        (glyph.x0, glyph.x1, glyph.y0, glyph.y1),
        line,
    ))
}

/// What a mark could be: one character of the bank, and how well the mark's ink agreed with
/// the closest face of that character.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    ch: char,
    /// Which character of the bank this is, so the ink as that character lays it down can
    /// settle a reading the blurred grids left tied without measuring every candidate's.
    held: usize,
    /// The agreement the answer is scored by, on the blurred grids and less what the two
    /// marks' shapes stand apart — or the floor it was measured against, where the character
    /// agrees no better than that ([`score_against`]).
    score: f32,
    /// Which FACE of the bank cuts the character the way the mark's ink agreed with: `None`
    /// where no face of it agreed better than the floor it was measured against.
    face: Option<usize>,
    /// Whether this character is held for the CLASS comparison alone ([`Alike`]): the closest
    /// figure and the closest letter are measured whatever the narrowing made of them, so that
    /// a mark whose class the ink leaves open never loses one of the two before it is weighed
    /// — but a character the narrowing dropped is not one of the characters the mark is READ
    /// as, which stay the ones the narrowing kept.
    only_class: bool,
}

/// How far a mark's ink stands from the cut `cut` of one character in everything but the
/// grid: what each is MADE of ([`Mark::shape_apart`]) and where each STANDS on its line
/// ([`Mark::stands_apart`]).
///
/// What a comparison of the two grids cannot see. How wide each is SET is NOT part of it,
/// because a character is held in the bank in a few dozen faces and the comparison takes each
/// character's own closest one: the widths of two cuts from two different faces say which of
/// the bank's faces stands nearer the page rather than which character the ink is, and a mark
/// whose own ink the page drew short of its width — a stroke that broke, an apex the
/// anti-aliasing rounded off — would be read as whichever character some face cuts that
/// narrow. Inside ONE face the widths ARE the comparison, and that is where they are weighed
/// ([`nearer_in_face`]).
fn apart_of(mark: &Mark, cut: &Mark) -> f32 {
    SHAPE_APART * mark.shape_apart(cut) + STANDS_APART * mark.stands_apart(cut)
}

/// What a mark's ink CARRIES that the cut `cut` of one character does not, and where each
/// STANDS on its line: the distance the comparison of the ink AS EACH IS REALLY DRAWN is
/// measured against ([`sharp_against`]).
///
/// The strokes and counters the CUT has and the mark has not are left out of it, which is what
/// tells this measure from [`apart_of`]: this one settles a reading the blurred grids left
/// undecided, and there the ink the page DROPPED says nothing — a dot that merged with the stem
/// it belongs to, a counter that filled in, a thin stroke that broke, each leaves the character
/// its page drew carrying one mark fewer than the bank draws it with ([`STROKE_LOST`]). Ink the
/// mark carries that the character is NOT drawn with is the other way about: no closeness of
/// the ink the two share accounts for it, so a mark drawn around two counters is not the
/// character drawn around one.
fn carried_apart_of(mark: &Mark, cut: &Mark) -> f32 {
    SHAPE_APART * mark.shape.gained_over(&cut.shape) + STANDS_APART * mark.stands_apart(cut)
}

/// How well `mark`'s ink agrees with the character `glyph`, by the measure the answer is
/// scored by: its closest face, or `floor` where no face of it agrees better than that, and
/// the FACE of the character whose ink it agreed with that closely — `None` where no face of
/// it beat `floor`, so there is no face to report.
///
/// The measure takes the character's OWN best face, because a character is held in the bank
/// at several sizes and weights and the face whose blurred grid a mark meets best is not
/// always the one whose strokes land exactly where the mark's do: asking one face for both
/// this and [`sharp_against`] would score a character on a face that is a size away from the
/// page's, which is evidence about the bank rather than about the ink.
///
/// A face is measured only while it can still raise the answer: the best found so far is
/// what the next face has to beat, `floor` is what the first of them has to beat, and
/// `likeliest` — the face whose ink the mark shares most of as the grids stand — is measured
/// before the rest, so the figure the others are held against is nearly the answer from the
/// start (see [`Grid::best_shifted_above`]).
///
/// Which face that was is what says what the page is SET IN: the characters of one line are
/// cut by one face, so the face most of a line's marks agreed with is the line's own, and a
/// mark some other face of the bank happens to fit is read in the line's instead
/// ([`super::settle_faces`]).
fn agreed_against(
    mark: &Mark,
    glyph: &Glyph,
    floor: f32,
    likeliest: usize,
) -> (f32, Option<usize>) {
    let mut best = floor;
    let mut found = None;
    for cut in glyph
        .faces
        .get(likeliest)
        .into_iter()
        .chain(glyph.faces.iter())
    {
        let apart = apart_of(mark, &cut.ink);
        // What this face has to beat is the best found so far and the shapes' own distance
        // on top of it, and the answer is raised only where it really was beaten: a floor a
        // face failed to reach is reported as the floor itself rather than as what adding
        // and subtracting that distance rounded it to.
        let agreed = mark.agreement_above(&cut.ink, best + apart);
        if agreed > best + apart {
            best = agreed - apart;
            found = Some(cut.face);
        }
    }
    (best, found)
}

/// How much of the mark's ink and the character's is the same ink exactly where each lays it
/// down, over that character's own closest face, or `floor` where no face of it shares more
/// than that: the measure a reading the blurred grids left undecided is settled by
/// ([`settled`]).
///
/// Taken on the grids before they were blurred and WHERE THEY STAND, because both the blur
/// and the search over the shifts are what left the reading undecided. Blurring a grid a cell
/// wide spreads a stroke over its neighbours, and sliding a template a cell over the frame
/// moves every stroke of it that far: between them, a template whose strokes stand a cell
/// from the mark's — the crossbar of a `t` against the bare stem of an `l`, the arms of a
/// bracket against the bars of an `E`, the x-height of a small letter against the capital
/// height of its own capital — agrees with that mark as closely as the character it really is.
/// The frame is anchored on the line the mark stands on and scaled by that line's own
/// capitals, so where a character lays its ink inside that frame is what tells two such
/// characters apart, and that is what this measures.
///
/// Less what the two stand apart in what the mark's ink CARRIES that the character is not
/// drawn with and in where each STANDS on its line ([`carried_apart_of`]), and what the SIDES
/// of the two differ by ([`sides_of`], [`SIDES_APART`]), which is the one thing neither the
/// grids nor this measure can be asked for: a flat side and a bowl lay most of their ink in
/// the same cells, so what separates them is not how much of it is shared but WHERE each side
/// runs, and that is measured off the pixels either way.
fn sharp_against(mark: &Mark, glyph: &Glyph, floor: f32) -> f32 {
    let mut best = floor;
    for cut in &glyph.faces {
        let apart = carried_apart_of(mark, &cut.ink) + SIDES_APART * mark.sides_apart(&cut.ink);
        let agreed = mark.standing_agreement_above(&cut.ink, best + apart);
        if agreed > best + apart {
            best = agreed - apart;
        }
    }
    best
}

/// The same over ONE face of the bank alone: how much of the mark's ink and the ink that face
/// draws this character with is the same ink, less what the two stand apart by elsewhere, or
/// `floor` where it shares no more than that.
///
/// A character that face does not draw shares none of it.
fn sharp_in_face(mark: &Mark, glyph: &Glyph, face: usize, floor: f32) -> f32 {
    glyph
        .faces
        .iter()
        .find(|cut| cut.face == face)
        .map_or(floor, |cut| {
            let apart = carried_apart_of(mark, &cut.ink) + SIDES_APART * mark.sides_apart(&cut.ink);
            let agreed = mark.standing_agreement_above(&cut.ink, floor + apart);
            if agreed > floor + apart {
                agreed - apart
            } else {
                floor
            }
        })
}

/// Which of `candidates` a mark is named as: the character its ink agrees with most, and
/// where several agree with it as closely as the blurred grids can tell ([`TIED`]), the one
/// of those the ink tells apart from the rest — measured where the two characters are DRAWN
/// APART ([`told_apart`]), and where that says nothing, the one whose ink the mark really
/// shares most of.
///
/// The blur is what lets a stroke that lands half a cell off its template's meet it at all,
/// and it is also what makes a `t` and an `l`, a `D` and an `O`, a `6` and an `8` the same
/// ink: so where it cannot separate two characters, the ink as each of them lays it down
/// does, and how straight each of their SIDES runs besides ([`sharp_against`]). The score
/// reported is the agreement itself, which is what every threshold downstream of the naming is
/// measured in.
///
/// Only the characters the blurred grids left TIED are measured that closely, and the pair
/// comparison is of the ink the one lays down and the other does not: two characters that are
/// the same letterform but for a stroke — the leg of an `R` against the bowl of a `P`, the
/// foot of an `E` against the arm of an `F` — share so much of their ink that the share they
/// do not is the only part of either that is evidence, and weighing the whole of two such
/// grids against each other decides them on how well the bank's cut of the common part
/// happens to fit instead.
///
/// And where neither measure separates two characters, the reading STAYS with the one already
/// held: the ink as drawn may unseat it only by a margin ([`ALIKE_SHARP`]), since a hair of it
/// either way is where the page's own rendering laid the strokes the two characters SHARE —
/// most of either grid, and no evidence at all about which of them was drawn. A reading taken
/// on such a hair is a reading taken on a rounding: it names one character for another over the
/// fraction of a cell by which two cuts of ONE letterform never land exactly together.
fn settled(mark: &Mark, candidates: &[Candidate], in_face: Option<usize>) -> Option<Candidate> {
    let best = candidates
        .iter()
        .copied()
        .reduce(|held, found| if found.score > held.score { found } else { held })?;
    let sharp_of = |candidate: &Candidate| -> f32 {
        let held = &bank()[candidate.held];
        // The ink as the character is really drawn: over the character's own faces, or over
        // the one face the reading is held to, where it is held to one ([`name_mark_in_face`]).
        match in_face {
            None => sharp_against(mark, held, 0.0),
            Some(face) => sharp_in_face(mark, held, face, 0.0),
        }
    };
    // The character the blurred grids put ahead is the reading, and another of the ones they
    // left tied with it takes its place only where the ink as drawn, or the stroke the two are
    // DRAWN APART by, really separates the two.
    let mut chosen: Option<Candidate> = None;
    let mut sharpest = 0.0f32;
    for candidate in candidates
        .iter()
        .filter(|candidate| candidate.score >= best.score - TIED)
    {
        let sharp = sharp_of(candidate);
        let nearer = match chosen.as_ref() {
            None => true,
            // What the two characters are drawn APART by decides between them where it is ink
            // enough to decide anything; where it is not, the ink as each of them draws it does
            // — and then only where it puts the other character ahead by more than the fraction
            // of a cell two renderings of ONE letterform differ by ([`ALIKE_SHARP`]). A hair
            // either way is where the page's own rendering laid the strokes the two characters
            // SHARE, which is most of either grid and says nothing about which of them the page
            // drew; reading it as evidence hands the answer to a rounding.
            Some(held) => match told_apart(mark, candidate, held) {
                Some(Ordering::Greater) => true,
                Some(_) => false,
                None => sharp > sharpest + ALIKE_SHARP,
            },
        };
        if nearer {
            chosen = Some(*candidate);
            sharpest = sharp;
        }
    }
    Some(chosen.unwrap_or(best))
}

/// Which of two characters a mark's ink is, measured ONLY where the two are DRAWN APART:
/// `Greater` for `one`, `Less` for `other`, and `None` where the two are not drawn apart
/// enough for that ink to say anything.
///
/// Two characters cut from one letterform — an `R` and a `P`, an `E` and an `F`, a `G` and a
/// `C`, an `O` and a `Q` — lay most of their ink in the same cells, and at the size a page is
/// drawn at that common ink is the greater part of either grid. A comparison over the WHOLE
/// grid is then settled by how exactly the bank's cut of that common part meets the page's own
/// rendering of it, which is evidence about the bank's faces and not about which character the
/// page drew: the one part of either grid that IS evidence is the ink the one character lays
/// down and the other does not — the leg, the arm, the stroke that closes a counter — and
/// whether the mark carries it.
///
/// Measured in ONE face, and on the ink as each character is really drawn: the ink of two cuts
/// from two different faces differs by the faces' own letterforms as much as by the two
/// characters, and the blur that lets a stroke landing half a cell off its template's still
/// meet it is also what would spread that one stroke of difference over the cells the two
/// characters share. What covers that half cell here is the SHIFT: the two cuts are laid over
/// the mark at the one shift that fits the ink BOTH of them draw best, which is most of either
/// grid, and the ink they are drawn apart by is then measured where it really stands.
fn told_apart(mark: &Mark, one: &Candidate, other: &Candidate) -> Option<Ordering> {
    // Only two characters of ONE CLASS are told apart this way, and ink that is nothing but a
    // BARE STEM is told apart from nothing at all.
    //
    // A figure and the letter it was cut from — a `0` and an `O`, a `5` and an `S`, a `6` and a
    // `G` — are one letterform at two proportions, so the ink the one lays down and the other
    // does not is the proportion rather than a stroke: which of the two such a mark is, is the
    // width's to say ([`set_apart`]) and the word's ([`Alike`]), and this has nothing to add to
    // it. Nor has it anything to say about a figure against a letter of ANOTHER letterform: what
    // tells a `6` from a `B` is the whole of either grid and not one stroke of it, while the
    // stroke the two are drawn apart by is the part of a figure's own bowl a page's rendering is
    // least faithful to.
    //
    // Ink that is nothing but a bare stem is the case the ink cannot settle, and WHICH of the
    // stems such a mark is, is never the ink's to say at all: a face draws its capital i, its
    // small l, its figure one and its bar as one bar but for a serif, a foot or a flag, so which
    // of them a mark is, is what the face that drew it says and the word it stands in settles
    // ([`StemSet`], [`super::settle_stems`]) — and a serif the page's own rendering left a
    // fraction of may not stand for another of them instead. A mark carrying a stroke of its OWN
    // beside a stem, held against ONE stem and one character that is no stem, is not that case:
    // the dot of an `i` beside the bare stem of an `l` is ink the one is drawn with and the
    // other is not, like any other stroke of a letterform, and whether the mark carries it is
    // what says which of them it is.
    let stems = (STEMS.contains(&one.ch), STEMS.contains(&other.ch));
    let for_the_word = (stems.0 && stems.1) || ((stems.0 || stems.1) && mark.is_bare_stem());
    if !one.ch.is_ascii_alphanumeric()
        || !other.ch.is_ascii_alphanumeric()
        || one.ch.is_ascii_digit() != other.ch.is_ascii_digit()
        || for_the_word
    {
        return None;
    }
    let decide = |ours: f32, theirs: f32| match () {
        () if ours - theirs > APART_MARGIN => Some(Ordering::Greater),
        () if theirs - ours > APART_MARGIN => Some(Ordering::Less),
        () => None,
    };
    let (carried_one, carried_other) = carried_apart(mark, one, other)?;
    match (carried_one, carried_other) {
        // One character is the other AND A STROKE MORE: the mark is that character where it
        // carries the stroke, and the other where it does not.
        (Some(one), None) => decide(one, CARRIED_APART),
        (None, Some(other)) => decide(CARRIED_APART, other),
        // EACH of the two lays down ink the other does not, or NEITHER does: either the two are
        // two letterforms — a flat side against a bowl, a shoulder against a bar — and which of
        // THOSE a mark is, is what the ink as each of them is drawn and how straight each of
        // their sides runs already measure ([`sharp_against`], [`sides_of`]) over the whole of
        // either grid, where a difference of letterform stands; or they are ONE letterform at
        // two proportions — a figure and the letter it was cut from — and no stroke of either is
        // evidence about which of them the page drew at all: which it is, is then the width's to
        // say ([`set_apart`]) and the word's ([`Alike`]).
        _ => None,
    }
}

/// The cut each of two characters is drawn as in ONE face of the bank: the face either of them
/// was read from where that face draws the other too, and any face of the bank that draws both
/// otherwise. `None` where no one face draws both.
///
/// Why one face: the ink of two cuts from two different faces differs by the faces' own
/// letterforms as much as by the two characters, so a comparison of the two characters is a
/// comparison inside one face or it is no comparison of characters at all.
///
/// WHICH face: the face whose cut of a character the mark's own ink agreed with BEST, then the
/// other character's, and the first face of the bank that draws both where neither was read from
/// one. The best-agreeing face is the one standing nearest the page's own rendering, which is
/// what makes its two cuts a comparison of the two CHARACTERS: a face that draws them as nearly
/// the same ink — a raster so small that an `8` and a `9` are one bitmap — reports that the two
/// are hardly drawn apart at all, and taking whichever of the bank's faces happens to come first
/// asks exactly such a face as readily as the page's own. The choice is made on the two
/// agreements, so it does not depend on which of the two characters the comparison asks about
/// first.
fn cuts_of_one_face(
    one: &Candidate,
    other: &Candidate,
) -> Option<(&'static Mark, &'static Mark)> {
    let (held_one, held_other) = (&bank()[one.held], &bank()[other.held]);
    let cut_in = |glyph: &'static Glyph, face: usize| -> Option<&'static Mark> {
        glyph
            .faces
            .iter()
            .find(|cut| cut.face == face)
            .map(|cut| &cut.ink)
    };
    let draws_both =
        |face: usize| cut_in(held_one, face).is_some() && cut_in(held_other, face).is_some();
    // The two characters' own faces, the one whose ink agreed with the mark more closely first,
    // and of two that agreed alike the lower-numbered of them.
    let mut read_from = [(one.score, one.face), (other.score, other.face)];
    read_from.sort_by(|held, found| {
        found
            .0
            .total_cmp(&held.0)
            .then_with(|| held.1.cmp(&found.1))
    });
    let face = match read_from
        .into_iter()
        .filter_map(|(_, face)| face)
        .find(|face| draws_both(*face))
    {
        Some(face) => face,
        None => held_one
            .faces
            .iter()
            .map(|cut| cut.face)
            .find(|face| draws_both(*face))?,
    };
    Some((cut_in(held_one, face)?, cut_in(held_other, face)?))
}

/// How much of the ink EACH of two characters lays down and the other does not the mark
/// carries, as a share of that ink: `None` for a character the other's own ink accounts for
/// entirely, where there is too little of that ink to measure anything by ([`DRAWN_APART`]),
/// and `None` for the pair where no one face of the bank draws both characters.
///
/// Both shares are measured in ONE face and on the ink as each character is really drawn: the
/// ink of two cuts from two different faces differs by the faces' own letterforms as much as by
/// the two characters, and the blur that lets a stroke landing half a cell off its template's
/// still meet it is also what would spread that one stroke of difference over the cells the two
/// characters share. What covers that half cell here is the SHIFT: the two cuts are laid over
/// the mark at the one shift that fits the ink BOTH of them draw best, which is most of either
/// grid, and the ink they are drawn apart by is then measured where it really stands.
fn carried_apart(
    mark: &Mark,
    one: &Candidate,
    other: &Candidate,
) -> Option<(Option<f32>, Option<f32>)> {
    let (cut_one, cut_other) = cuts_of_one_face(one, other)?;
    // The cell a cut lays over the mark's cell `row`, `column` when it is moved `across` cells
    // right and `down` cells down; nothing, where that takes it outside the frame.
    let laid = |cut: &Mark, row: usize, column: usize, (across, down): (isize, isize)| -> f32 {
        let (row, column) = (row as isize + down, column as isize + across);
        if (0..FINE as isize).contains(&row) && (0..FINE as isize).contains(&column) {
            cut.sharp.cells[row as usize * FINE + column as usize]
        } else {
            0.0
        }
    };
    // Where the two cuts stand against the mark: the shift of them that lays the ink BOTH
    // characters draw — most of either grid — over the mark's own best. The two are moved
    // TOGETHER, so the ink they are drawn apart by is measured at the one place their common ink
    // says they stand.
    let shared = |shift: (isize, isize)| -> f32 {
        let mut shared = 0.0f32;
        for row in 0..FINE {
            for column in 0..FINE {
                let common =
                    laid(cut_one, row, column, shift).min(laid(cut_other, row, column, shift));
                shared += mark.sharp.cells[row * FINE + column].min(common);
            }
        }
        shared
    };
    let shift = SHIFTS
        .iter()
        .copied()
        .map(|shift| (shared(shift), shift))
        .reduce(|held, found| if found.0 > held.0 { found } else { held })
        .map_or((0, 0), |(_, shift)| shift);
    // How much of the ink the one cut lays down and the other does not the mark carries, as a
    // share of that ink, where there is ink enough of it to measure ([`DRAWN_APART`]).
    let floor = DRAWN_APART * (cut_one.sharp.ink + cut_other.sharp.ink) / 2.0;
    let carried = |ours: &Mark, theirs: &Mark| -> Option<f32> {
        // The ink `ours` lays down and `theirs` does not, where the two stand against the mark.
        let mut only = [0f32; FINE * FINE];
        let mut apart = 0.0f32;
        for row in 0..FINE {
            for column in 0..FINE {
                let difference =
                    (laid(ours, row, column, shift) - laid(theirs, row, column, shift)).max(0.0);
                only[row * FINE + column] = difference;
                apart += difference;
            }
        }
        if apart <= floor {
            return None;
        }
        // How much of that ink the mark carries, over a one-cell search of the stroke's OWN:
        // one face draws the leg of an `R` or the arm of an `F` at an angle another draws
        // straighter, and the page's own rendering lays every stroke down a fraction of a cell
        // from where the face that cut the template laid it, so the stroke stands a cell from
        // where this face lays it — as a WHOLE. Ink that meets it a cell one way in one place
        // and a cell the other way in another is not that stroke: it is the ink of the strokes
        // BOTH characters draw, the terminals of a `C` either side of the bar of a `G`.
        let carried = SHIFTS
            .iter()
            .map(|(across, down)| {
                let mut carried = 0.0f32;
                for row in 0..FINE {
                    for column in 0..FINE {
                        let (at_row, at_column) = (row as isize + down, column as isize + across);
                        if !(0..FINE as isize).contains(&at_row)
                            || !(0..FINE as isize).contains(&at_column)
                        {
                            continue;
                        }
                        carried += mark.sharp.cells[row * FINE + column]
                            .min(only[at_row as usize * FINE + at_column as usize]);
                    }
                }
                carried
            })
            .fold(0.0f32, f32::max);
        Some(carried / apart)
    };
    Some((carried(cut_one, cut_other), carried(cut_other, cut_one)))
}

/// The character `mark` is drawn with, over the bank, by the three steps of [`recognise`].
fn name_mark(mark: &Mark) -> Option<Named> {
    named_from(mark, &candidates(mark), None)
}

/// The character `mark` is drawn with IN ONE FACE of the bank: the character that face cuts
/// the way the mark's ink is laid down, whatever the rest of the bank holds.
///
/// What it is FOR: a page's text is set in one face, so the characters a LINE is read as are
/// that face's. Only the ONE face is measured, which is a fraction of the comparison against
/// the whole bank, and every character of it is: the shortlist [`candidates`] narrows to is
/// what makes comparing the whole bank affordable, and there is nothing to narrow here.
///
/// Measured exactly as the comparison against the whole bank measures a character
/// ([`agreed_against`]), the distance in everything but the grid ([`apart_of`]) included: what
/// this reading is FOR is to be weighed against the one the bank gave ([`super::settle_faces`]),
/// and two agreements measured against different costs cannot be weighed against each other at
/// all — the one measured against the lesser cost stands higher for having been measured that
/// way rather than for agreeing with the ink any better.
fn name_mark_in_face(mark: &Mark, face: usize) -> Option<Named> {
    if mark.fine.ink <= 0.0 {
        return None;
    }
    let bank = bank();
    let mut held = Ranking::<Candidate, CLOSE_LOOK>::new();
    for (index, glyph) in bank.iter().enumerate() {
        let Some(cut) = glyph.faces.iter().find(|cut| cut.face == face) else {
            continue;
        };
        let floor = held.poorest().unwrap_or(NAMING_FLOOR);
        let apart = apart_of(mark, &cut.ink);
        let agreed = mark.agreement_above(&cut.ink, floor + apart);
        if agreed <= floor + apart {
            continue;
        }
        let score = agreed - apart;
        held.offer(
            score,
            Candidate {
                ch: glyph.ch,
                held: index,
                score,
                face: Some(face),
                only_class: false,
            },
        );
    }
    named_from(mark, &held.taken(), Some(face))
}

/// Which of the [`STEMS`] the FACE that named a mark draws as the SAME BARE STEM its ink is:
/// every stem that face cuts as nothing but a stem, where the mark's own ink is nothing but a
/// stem too ([`Mark::is_bare_stem`]). Empty for a mark named as no stem at all, and for one
/// whose ink carries a stroke of its own.
///
/// These are the characters the ink cannot tell apart, which is not the same as the characters
/// that AGREE with it closely: a face that gives its capital i a serif, its small l a foot or
/// its figure one a flag draws them apart, so a bar drawn in that face is the one of them that
/// face draws as a bar, however closely the cuts of the others happen to meet a blurred mark.
/// Where the face draws two of them alike, nothing about the ink says which it is, and the
/// word the mark stands in settles it ([`super::settle_stems`]).
fn stems_of(mark: &Mark, best: &Candidate) -> StemSet {
    let Some(face) = best
        .face
        .filter(|_| STEMS.contains(&best.ch) && mark.is_bare_stem())
    else {
        return StemSet::default();
    };
    STEMS
        .iter()
        .filter(|stem| {
            bank()
                .iter()
                .find(|glyph| glyph.ch == **stem)
                .and_then(|glyph| glyph.faces.iter().find(|cut| cut.face == face))
                .is_some_and(|cut| cut.ink.is_bare_stem())
        })
        .fold(StemSet::default(), |held, stem| held.with(*stem))
}

/// How well `mark`'s ink agrees with the character `glyph` AS ONE FACE of the bank cuts it, by
/// the measure the naming is scored by, or `floor` where that face agrees no better than that
/// — a face that does not draw the character included.
///
/// The same measure as [`name_mark_in_face`] scores that face's own reading by, since the two
/// are weighed against each other ([`super::settle_faces`]).
fn agreed_in_face(mark: &Mark, glyph: &Glyph, face: usize, floor: f32) -> f32 {
    glyph
        .faces
        .iter()
        .find(|cut| cut.face == face)
        .map_or(floor, |cut| {
            let apart = apart_of(mark, &cut.ink);
            let agreed = mark.agreement_above(&cut.ink, floor + apart);
            if agreed > floor + apart {
                agreed - apart
            } else {
                floor
            }
        })
}

/// Which of the characters `named` a mark is read as, and what that reading leaves open.
fn named_from(mark: &Mark, found: &[Candidate], in_face: Option<usize>) -> Option<Named> {
    // What the mark is READ as is taken from the characters the narrowing kept; the closest
    // figure and the closest letter it held back are for the CLASS comparison alone
    // ([`Candidate::only_class`]), so holding them changes no reading.
    let named: Vec<Candidate> = found
        .iter()
        .copied()
        .filter(|candidate| !candidate.only_class)
        .collect();
    let named = named.as_slice();
    let best = settled(mark, named, in_face)?;
    if best.score < MIN_MATCH {
        return None;
    }
    // Which of the [`STEMS`] the face that named this mark draws as the same bare stem its ink
    // is ([`stems_of`]).
    let stems = stems_of(mark, &best);
    // Whether the shape left the reading OPEN: a bar is not a character of a word at all; and
    // where the mark is a stem the shape may not tell the stems apart — the face draws two of
    // them as the one bar the ink is, or the best of the others it could be agrees with the ink
    // as closely.
    //
    // So does a mark whose ink agrees best with a mark of PUNCTUATION where a letter or a
    // figure agrees as closely as the blurred grids and the ink as drawn can tell the two
    // apart ([`TIED`]): the words of a page are set with letters and figures, and the
    // punctuation it really sets inside one — the point of an amount, the hyphen of an
    // identifier, the colon after a label — is a mark of a cell or two that no letter of its
    // line is shaped anything like, while the brackets, braces and solidi a letter whose own
    // stroke the page drew thin or short comes out as stand within a hair of it. Which of the
    // two it is, is then read off the word the mark stands in ([`super::settle_stems`]), and a
    // mark standing in no word at all is left as the comparison named it.
    let letters = || {
        named
            .iter()
            .filter(|candidate| {
                candidate.ch.is_ascii_alphanumeric() && candidate.score >= MIN_MATCH
            })
            .map(|candidate| candidate.score)
            .fold(0.0f32, f32::max)
    };
    let open = best.ch == '|'
        || stems.beside(best.ch)
        || (STEMS.contains(&best.ch)
            && named
                .iter()
                .filter(|candidate| candidate.ch != best.ch && STEMS.contains(&candidate.ch))
                .any(|candidate| best.score - candidate.score <= STEM_MARGIN))
        || (!best.ch.is_ascii_alphanumeric() && best.score - letters() <= TIED);
    // The best LETTER OR FIGURE the same ink could be, for an open reading inside a word to
    // be settled by: a mark whose ink agrees best with a bar, or with one bare stem over
    // another, may be a character whose own ink is nearly a stem — the `t` of a face whose
    // crossbar barely reaches past it — and that character is what such a mark reads as.
    let letter = named
        .iter()
        .filter(|candidate| candidate.ch.is_ascii_alphanumeric() && candidate.score >= MIN_MATCH)
        .reduce(|held, found| if found.score > held.score { found } else { held })
        .map(|candidate| candidate.ch);
    // Which figure and which letter the ink agreed with as closely as the best of the two,
    // where the mark is a character of a word at all: the pair whose class the word the mark
    // stands in settles ([`Alike`]).
    //
    // The bare STEMS are left out of it, both as the reading and as either side of the pair:
    // the capital i, the small l and the figure one are the same case of the same rule, and
    // they are settled by the ink the FACE draws each of them with and the word they stand in
    // ([`StemSet`], [`super::settle_stems`]), which says which of the three a bar is where this
    // would only say which class it belongs to.
    //
    // Measured on the BLURRED grids and on the ink as drawn alike: the blur is what makes two
    // characters that differ by one stroke of a letterform the same grid, so a pair the sharp
    // ink does separate — a flat side against a bowl, a bar against a shoulder — is a pair the
    // ink DID decide, and the word it stands in has nothing to add to it.
    //
    // And the two have to be ONE LETTERFORM at two proportions to begin with
    // ([`CUT_FROM_ONE_LETTERFORM`]): that is the whole of what leaves which CLASS a mark belongs
    // to open, since a figure and the letter of another letterform are told apart by the whole
    // of either grid.
    let outside_stems = |ch: char| !STEMS.contains(&ch);
    let sharp_of = |candidate: &Candidate| -> f32 {
        let held = &bank()[candidate.held];
        match in_face {
            None => sharp_against(mark, held, 0.0),
            Some(face) => sharp_in_face(mark, held, face, 0.0),
        }
    };
    let alike = if best.ch.is_ascii_alphanumeric() && outside_stems(best.ch) {
        let sharpest = sharp_of(&best);
        let closest = |which: &dyn Fn(char) -> bool| -> Option<Candidate> {
            found
                .iter()
                .copied()
                .filter(|candidate| {
                    which(candidate.ch)
                        && candidate.score >= MIN_MATCH
                        && candidate.score >= best.score - ALIKE
                        && sharp_of(candidate) >= sharpest - ALIKE_SHARP
                })
                .reduce(|held, found| if found.score > held.score { found } else { held })
        };
        let figure = closest(&|ch: char| ch.is_ascii_digit() && cut_from(best.ch, ch));
        let letter = closest(&|ch: char| ch.is_ascii_alphabetic() && cut_from(best.ch, ch));
        // The pair is the character the ink NAMED and the closest character of the OTHER class:
        // what it is for is the one question the ink of a single mark cannot answer, which class
        // the mark belongs to, and that question is about the character it was read as. A pair
        // of two characters neither of which the ink named — the closest figure beside some
        // letter the reading already passed over — is a pair of two letterforms, and setting the
        // reading to whichever of THOSE two the mark's width stands nearer puts a character the
        // ink never named on the page.
        match (figure, letter) {
            (Some(figure), Some(letter))
                if figure.held == best.held || letter.held == best.held =>
            {
                Alike {
                    figure: Some(figure.ch),
                    letter: Some(letter.ch),
                }
            }
            _ => Alike::default(),
        }
    } else {
        Alike::default()
    };
    // Which of such a pair the mark's own WIDTH says it is, where the face it was read from sets
    // the two apart at all ([`set_apart`]): a figure and the letter it was cut from differ in
    // nothing but how wide that face sets them, so the width is the comparison and the reading
    // is the nearer of the two. The pair is still reported as the pair it is: what the width
    // settles is which character the INK is nearest, and a word that is a NUMBER settles the
    // class of its own characters over that ([`super::settle_stems`]).
    let ch = match alike.both() {
        Some((figure, letter)) => set_apart(mark, figure, letter, best.face).unwrap_or(best.ch),
        None => best.ch,
    };
    Some(Named {
        ch,
        score: best.score,
        open,
        letter,
        stems,
        alike,
        face: best.face,
    })
}

/// Which of two characters a mark's own WIDTH says it is, as the face it was read from cuts
/// them: the one that face sets NEARER the width of the mark's own ink. `None` where that face
/// sets the two characters ALIKE ([`WIDTHS_ALIKE`]), so the width says nothing, or where there
/// is no one face to measure in.
///
/// What the width is held against is how far apart the face sets the TWO CUTS, since that is
/// what decides whether the width says anything at all: two cuts the face sets inside one cell
/// of each other stand inside the very cell the blur and the one-cell search cover, and the
/// width then adds nothing to what the grids already measured. Where the face does set them
/// apart, the mark's own width is measured off its pixels in the capital heights of its line —
/// a measure far finer than that cell — and the nearer of the two cuts is the reading, wherever
/// in the span between them the mark stands.
///
/// A figure and the letter it was cut from are the same ink but for a proportion: the ring of a
/// `0` against the wider ring of an `O`, the spine of a `5` against the wider spine of an `S`,
/// the bowl of a `6` against the bowl of a `G`. Inside ONE face those two widths are that face's
/// own and are therefore comparable, which is exactly why the widths are left out of the
/// comparison ACROSS faces ([`apart_of`]): there they say which of the bank's faces stands nearer
/// the page. The grids cannot be asked for this at all — two cuts of one letterform stand about
/// a cell apart there, which the blur and the one-cell search cover between them — and a mark
/// measured in capital heights carries its own width whatever size the page was drawn at.
fn set_apart(mark: &Mark, one: char, other: char, face: Option<usize>) -> Option<char> {
    let face = face?;
    let width_of = |ch: char| -> Option<f32> {
        bank()
            .iter()
            .find(|glyph| glyph.ch == ch)
            .and_then(|glyph| glyph.faces.iter().find(|cut| cut.face == face))
            .map(|cut| cut.ink.width)
    };
    let (one_width, other_width) = (width_of(one)?, width_of(other)?);
    if (one_width - other_width).abs() <= WIDTHS_ALIKE {
        return None;
    }
    let (one_apart, other_apart) = (
        (mark.width - one_width).abs(),
        (mark.width - other_width).abs(),
    );
    Some(if one_apart < other_apart { one } else { other })
}

/// The characters `mark` could be, each with how well its ink agreed with that character's
/// closest face: the [`CLOSE_LOOK`] the two narrowing steps keep, and the closest FIGURE and
/// the closest LETTER besides.
///
/// Those two are kept whatever the narrowing made of them because a figure and a letter cut
/// from one letterform are what a mark drawn small and enlarged cannot separate ([`Alike`]),
/// and the narrowing measures the grids WHERE THEY STAND: two cuts of one letterform at
/// different widths stand a cell apart there, which is the very difference the one-cell search
/// of the step after it covers. Keeping the closest of each class costs that step two
/// characters more and is what lets the reading be settled by the line's own face
/// ([`nearer_in_face`]) or by the word the mark stands in, instead of by whichever of the two
/// the narrowing happened to drop.
///
/// The PROPORTIONS cannot separate two characters that stand EQUALLY near: a face sets its `H`
/// and its `N` on one advance, with the same two stems and about the same ink, so the distance
/// from a mark to each of them is the same number. Where that number is the poorest the
/// shortlist holds, every character standing exactly as near as it is kept beside it — a
/// shortlist of a fixed length would otherwise drop one of them for the order the bank happens
/// to hold them in, and the character the page was drawn with is dropped as readily as any
/// other, before the comparison that would have found it. What that costs is the characters
/// tied with the poorest, which the bank bounds.
///
/// Each step measures a character only while it can still change the step's answer: the
/// poorest character the shortlist holds is what the next one has to beat to enter it, and a
/// character that cannot reach [`NAMING_FLOOR`] enters no reading at all, so the agreement
/// kept for it is that floor rather than the exact figure.
fn candidates(mark: &Mark) -> Vec<Candidate> {
    let bank = bank();
    // The closest FIGURE and the closest LETTER by those same proportions, which is the one
    // measure taken over every character the bank holds: how wide and how tall a mark stands
    // is also exactly what separates a figure from the letter it was cut from, so the pair the
    // class comparison needs is the pair this step already ranks.
    let mut figure = Ranking::<usize, 1>::new();
    let mut letter = Ranking::<usize, 1>::new();
    let mut apart_of: Vec<(f32, usize)> = Vec::with_capacity(bank.len());
    for (index, candidate) in bank.iter().enumerate() {
        let apart = candidate
            .faces
            .iter()
            .map(|cut| mark.proportion_distance(&cut.ink))
            .fold(f32::MAX, f32::min);
        apart_of.push((apart, index));
        if candidate.ch.is_ascii_digit() {
            figure.offer(-apart, index);
        } else if candidate.ch.is_ascii_alphabetic() {
            letter.offer(-apart, index);
        }
    }
    // The [`SHORTLIST`] characters whose proportions stand nearest the mark's, with every
    // character standing exactly as near as the poorest of them kept beside it.
    apart_of.sort_by(|held, found| held.0.total_cmp(&found.0));
    let poorest = apart_of
        .get(SHORTLIST - 1)
        .map_or(f32::INFINITY, |(apart, _)| *apart);
    let shortlisted: Vec<usize> = apart_of
        .iter()
        .take_while(|(apart, _)| *apart <= poorest)
        .map(|(_, index)| *index)
        .collect();
    let mut close = Ranking::<(usize, usize), CLOSE_LOOK>::new();
    for index in shortlisted {
        let mut scored = close.poorest().unwrap_or(0.0);
        // Which of the character's faces the mark's ink is closest to, as the grids stand:
        // the face the close look below measures FIRST, so that what every other face of
        // that character has to beat is already nearly the answer when it is measured.
        let mut closest = 0usize;
        for (at, cut) in bank[index].faces.iter().enumerate() {
            let agreed = mark.unshifted_agreement_above(&cut.ink, scored);
            if agreed > scored {
                scored = agreed;
                closest = at;
            }
        }
        close.offer(scored, (index, closest));
    }
    let kept = close.taken();
    let mut taken: Vec<(usize, usize, bool)> = kept
        .iter()
        .map(|(index, closest)| (*index, *closest, false))
        .collect();
    for also in figure.taken().into_iter().chain(letter.taken()) {
        if !taken.iter().any(|(index, _, _)| *index == also) {
            taken.push((also, 0, true));
        }
    }
    taken
        .into_iter()
        .map(|(index, closest, only_class)| {
            let (score, face) = agreed_against(mark, &bank[index], NAMING_FLOOR, closest);
            Candidate {
                ch: bank[index].ch,
                held: index,
                score,
                face,
                only_class,
            }
        })
        .collect()
}

/// What one mark was named: the character, how well its ink agreed with that character's,
/// and whether the shape left the reading OPEN — true for a mark that is a bare stem, which
/// several characters are drawn as, and for one named as a bar, which is no character of a
/// word at all (see [`STEMS`]).
#[derive(Debug, Clone, Copy)]
pub(super) struct Named {
    pub(super) ch: char,
    pub(super) score: f32,
    pub(super) open: bool,
    /// The best LETTER OR FIGURE this mark's ink could be, when its ink agreed with one at
    /// all: what the mark is read as where the reading is open and the mark stands inside a
    /// word, since the words of a page are set with letters and figures and a BAR is not one
    /// of them.
    pub(super) letter: Option<char>,
    /// Which of the [`STEMS`] this mark's ink did not separate: see [`StemSet`].
    pub(super) stems: StemSet,
    /// The figure and the letter this mark's ink agreed with alike, where it agreed with one
    /// of each that closely: see [`Alike`].
    pub(super) alike: Alike,
    /// Which FACE of the bank cuts the character this way, where one of them agreed with the
    /// ink at all: what the face a LINE is set in is read off ([`super::settle_faces`]).
    pub(super) face: Option<usize>,
}

impl Named {
    /// The character this mark's LETTERFORM is: the character it was named, or — where the
    /// ink left WHICH character it is OPEN — the letter or figure the same ink could be.
    ///
    /// What it is FOR: how far apart a face sets two marks is a property of the two
    /// LETTERFORMS it set them in ([`super::spacing`]), and the letterform of a mark whose
    /// reading the ink left open is the character that mark is READ as — the capital i, the
    /// small l or the figure one a bare stem turns out to be — not the bar the comparison
    /// named it, which is no character of a word at all and which a face sets in an advance
    /// of its own. Measuring a gap against a bar's advance where the page set a letter
    /// mis-states what the pair leaves between them by a good part of a word space, which is
    /// what reads one word as two.
    pub(super) fn letterform(&self) -> char {
        if self.open {
            self.letter.unwrap_or(self.ch)
        } else {
            self.ch
        }
    }

    /// This reading with which CLASS the mark belongs to left to the word it stands in: the
    /// figure and the letter of the one letterform it was read as either way ([`Alike`]).
    pub(super) fn between_classes(mut self, (figure, letter): (char, char)) -> Self {
        self.alike = Alike {
            figure: Some(figure),
            letter: Some(letter),
        };
        self
    }
}

/// Which of the [`STEMS`] a mark's ink did not separate from the character it was named as:
/// the ones that agree with that ink within [`STEM_MARGIN`] of the best of them, the best
/// itself included.
///
/// A face that gives its capital i a serif, its small l a tail or its figure one a flag draws
/// those apart, and the ink then says which of them a mark is; a face that draws two of them
/// as the same bare stem leaves a mark that is both at once, and which one it is is settled by
/// the word it stands in ([`super::settle_stems`]) rather than by a hair of agreement either
/// way.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct StemSet(u8);

impl StemSet {
    /// This set with `ch` in it, where `ch` is one of the [`STEMS`] at all.
    fn with(self, ch: char) -> Self {
        match STEMS.iter().position(|stem| *stem == ch) {
            Some(place) => Self(self.0 | 1 << place),
            None => self,
        }
    }

    /// Whether this set holds `ch`.
    pub(super) fn holds(&self, ch: char) -> bool {
        STEMS
            .iter()
            .position(|stem| *stem == ch)
            .is_some_and(|place| self.0 & 1 << place != 0)
    }

    /// Whether it holds a stem OTHER than `ch`: the ink did not separate the mark's own
    /// character from another the same face draws alike.
    pub(super) fn beside(&self, ch: char) -> bool {
        STEMS
            .iter()
            .any(|stem| *stem != ch && self.holds(*stem))
    }
}

/// The characters a face may draw as nothing but a stem: the capital i, the small l, the
/// figure one and the bar. Which of them a face gives a serif, a tail or a flag differs from
/// face to face, so a mark that is a bare stem is every one of them at once.
pub(super) const STEMS: &[char] = &['I', 'l', '1', '|'];

/// The FIGURE and LETTER pairs a face cuts from ONE LETTERFORM: the ring of a `0` and of an
/// `O`, the spine of a `5` and of an `S`, the bowl of a `6` and of a `G`, the two counters of
/// an `8` and of a `B`, the bar and arm of a `2` and of a `Z`, the bowl and tail of a `9` and
/// of a `g`, and the same letterforms where the letter is the small one.
///
/// Source: the pairs the bank's own faces draw as one letterform at two proportions, which is
/// what [`Alike`] is about — the pairs this module's own docs name, and the pairs the figure
/// against the letter suites of [`super::letterforms`] are set from. A figure and a letter of
/// ANOTHER letterform — a `7` beside a `T`, an `8` beside an `A`, a `4` beside an `A` — are two
/// letterforms, and which of those a mark is, is what the grids and the ink as drawn already
/// measure over the whole of either grid: a pair of them is not alike however closely the two
/// happen to agree with one mark's ink, and settling such a pair on the mark's WIDTH names a
/// character the ink put behind.
///
/// The bare [`STEMS`] are no part of it: the capital i, the small l and the figure one are the
/// same case of the same rule and are settled by the ink the FACE draws each of them with and
/// the word they stand in ([`StemSet`], [`super::settle_stems`]).
const CUT_FROM_ONE_LETTERFORM: &[(char, char)] = &[
    ('0', 'O'),
    ('0', 'o'),
    ('2', 'Z'),
    ('2', 'z'),
    ('5', 'S'),
    ('5', 's'),
    ('6', 'G'),
    ('8', 'B'),
    ('9', 'g'),
];

/// `one` and `other` as the FIGURE and the LETTER of one letterform, where that is what the two
/// characters are ([`CUT_FROM_ONE_LETTERFORM`]), in that order.
///
/// What it is FOR: two faces of the bank may read one mark as the figure and as the letter of
/// the same letterform, which is a disagreement about the mark's CLASS and not about its shape —
/// the one question a mark's own ink cannot answer ([`Alike`]) — and the word the mark stands in
/// settles it ([`super::settle_stems`]).
pub(super) fn one_letterform(one: char, other: char) -> Option<(char, char)> {
    CUT_FROM_ONE_LETTERFORM
        .iter()
        .copied()
        .find(|(figure, letter)| {
            (one, other) == (*figure, *letter) || (one, other) == (*letter, *figure)
        })
}

/// Whether `one` and `other` are the same character, or a figure and the letter that face cuts
/// it from ([`CUT_FROM_ONE_LETTERFORM`]) — with the bare [`STEMS`] left out either way.
fn cut_from(one: char, other: char) -> bool {
    if STEMS.contains(&one) || STEMS.contains(&other) {
        return false;
    }
    one == other
        || CUT_FROM_ONE_LETTERFORM
            .iter()
            .any(|(figure, letter)| (one, other) == (*figure, *letter) || (one, other) == (*letter, *figure))
}

/// Which FIGURE and which LETTER one mark's ink agrees with as closely as the best of the
/// two: where it holds one of each, nothing the ink carries says which of the two CLASSES
/// the mark belongs to.
///
/// A face cuts its figures and its letters from the same letterforms — the ring of its `0`
/// against the ring of its `O`, the stem of its `1` against the stem of its `l`, the spine of
/// its `5` against the spine of its `S` — and what tells two of those apart is a detail the
/// size a page is drawn at may not carry at all: a bowl a hair narrower, a counter a pixel
/// smaller, a terminal that stops a stroke short. A mark whose ink meets the figure and the
/// letter alike is therefore BOTH at once, and which of them it is, is settled by the word it
/// stands in ([`super::settle_stems`]) — exactly as a bare stem is — rather than by a hair of
/// agreement either way.
///
/// "Alike" is measured on the blurred grids AND on the ink as each character is really drawn
/// ([`sharp_against`]): the blur is what makes a flat side and a bowl, a bar and a shoulder the
/// same grid, so a pair the sharp ink separates is a pair the ink itself decided, and the word
/// has nothing to add to it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Alike {
    figure: Option<char>,
    letter: Option<char>,
}

impl Alike {
    /// The figure and the letter the ink left undecided between, where it left one of each:
    /// `None` for a mark whose class its own ink settled.
    pub(super) fn both(&self) -> Option<(char, char)> {
        self.figure.zip(self.letter)
    }
}

/// How close a FIGURE and a LETTER must agree with one mark's ink for which CLASS the mark
/// belongs to to be left open ([`Alike`]).
///
/// As close as the blurred grids can tell two characters apart at all ([`TIED`]), which is
/// what the same window measures everywhere else in this module: a figure and the letter it
/// was cut from are the same ink but for a bowl a hair narrower or a terminal that stops a
/// stroke short, and a page drawn small and enlarged carries no more of that than the blur
/// does. A page that carries it separates the two by far more — on the blurred grids or, where
/// the blur spread that one stroke over the cells beside it, on the ink as each character is
/// really drawn ([`sharp_against`]), which is the measure that separates them at all.
const ALIKE: f32 = TIED;

/// How close a FIGURE and a LETTER must agree with one mark's ink AS EACH OF THEM IS REALLY
/// DRAWN ([`sharp_against`]) for which CLASS the mark belongs to to be left open ([`Alike`]).
///
/// A third of one COLUMN of the frame's grid, as a share of the grid's own ink: a mark's sharp
/// ink and the cut of its own letterform never land exactly together — a stroke's anti-aliased
/// edge falls part way into the column beside it, and the page and the template round it
/// differently — so two characters that really are one letterform come out within about that of
/// each other however they are compared, while two that differ by a whole stroke of a
/// letterform come out further apart.
///
/// Measured on the ink as drawn and not on the blurred grids, because the blur is what spreads
/// one stroke of difference over the cells beside it ([`TIED`]): a pair the sharp ink separates
/// is a pair the ink itself decided, and the word the mark stands in — which says which CLASS
/// its characters belong to, evidence about the word rather than about the ink — may not stand
/// against a character the ink has already named.
const ALIKE_SHARP: f32 = 1.0 / (3.0 * FINE as f32);

/// How close the best of the other [`STEMS`] must score for a mark's shape to have left
/// which of them it is OPEN: a hair, since the four are the same ink only where the face
/// draws them so.
const STEM_MARGIN: f32 = 0.04;

/// How wide ink that is nothing but a STEM stands, against its own height
/// ([`Mark::is_bare_stem`]): a stem is an upright bar a stroke or two across, while the
/// characters a face draws with a stem AND something else — the bar of a `T`, the arm of an
/// `L`, the crossbar of an `f` — reach a good part of their own height across.
const STEM_WIDTH: f32 = 0.45;

/// The most CELLS of one row of the grid ink that is nothing but a stem may fill
/// ([`Mark::is_bare_stem`]): a frame is [`FRAME_WIDE`] capital heights across its [`FINE`]
/// cells, so a few of them is the stroke or two a stem is drawn with at any size, and more is
/// a stroke that reaches across a character's own width.
const STEM_CELLS: usize = 4;

/// How much of the most a cell of the grid holds a cell must hold to be INKED when a mark's
/// own rows are measured ([`Mark::is_bare_stem`]): enough to leave out the anti-aliased edge a
/// stroke leaves in the cell beside it, and not so much as to leave out the cells of a thin
/// stroke.
const STEM_CELL_INK: f32 = 0.35;

/// How close to the ninth decile of a line's mark heights a mark must stand to count as one
/// of the line's own CAPITALS when its height is measured ([`line_of`]): within a tenth,
/// which is the pixel or two a round letter overshoots a flat capital by at the sizes a page
/// is set at.
const NEAR_CAP: f32 = 0.9;

/// The `N` best-scoring items offered to it, best first: how each step of [`recognise`]
/// hands the next one the characters worth a closer look.
struct Ranking<T, const N: usize> {
    held: Vec<(f32, T)>,
}

impl<T, const N: usize> Ranking<T, N> {
    fn new() -> Self {
        Self {
            held: Vec::with_capacity(N + 1),
        }
    }

    fn offer(&mut self, score: f32, item: T) {
        if self.held.len() == N && self.held.last().is_some_and(|(worst, _)| score <= *worst) {
            return;
        }
        let at = self.held.partition_point(|(held, _)| *held > score);
        self.held.insert(at, (score, item));
        self.held.truncate(N);
    }

    /// The score of the POOREST item held, once the ranking is full: what an item has to
    /// beat to enter it at all, so a comparison that cannot reach this need not be finished.
    fn poorest(&self) -> Option<f32> {
        (self.held.len() == N)
            .then(|| self.held.last().map(|(score, _)| *score))
            .flatten()
    }

    fn taken(self) -> Vec<T> {
        self.held.into_iter().map(|(_, item)| item).collect()
    }
}

/// Where the line whose marks are `glyphs`, found in the rows `top..=bottom`, sets its
/// characters — measured off those marks.
///
/// A line's baseline is the row most of its marks stand on, and its capital height is how
/// tall the taller of them are, so the frame a mark is measured in is the line's own rather
/// than a size fixed in advance. Both are read off the marks the line really carries: the
/// median foot, and the ninth decile of the heights — which is the height of a capital on a
/// line that holds one, while the x-height letters that outnumber it do not pull it down and
/// the one mark that reaches past it (a currency sign, a bracket) does not pull it up. A
/// mark whose height stands right outside the rest — a full stop below, a ruling line drawn
/// through — is left out of both. A line no mark of that kind was found on is framed by the
/// band of rows it inks.
pub(super) fn line_of(glyphs: &[GlyphBox], top: usize, bottom: usize) -> Line {
    // Saturating: the band's own rows are what this is measured over, so a band with
    // nothing between its bounds is one row rather than a height no page has.
    let band = Line {
        baseline: (bottom + 1) as f32,
        cap: (bottom.saturating_sub(top) + 1) as f32,
    };
    let heights: Vec<f32> = glyphs.iter().map(|glyph| glyph.height() as f32).collect();
    let Some(middle) = super::quantile(&heights, 0.5) else {
        return band;
    };
    let kept: Vec<&GlyphBox> = glyphs
        .iter()
        .filter(|glyph| {
            let height = glyph.height() as f32;
            height <= 2.0 * middle && height >= 0.3 * middle
        })
        .collect();
    let feet: Vec<f32> = kept.iter().map(|glyph| (glyph.y1 + 1) as f32).collect();
    let kept_heights: Vec<f32> = kept.iter().map(|glyph| glyph.height() as f32).collect();
    match (
        super::quantile(&feet, 0.5),
        super::quantile(&kept_heights, 0.9),
    ) {
        (Some(baseline), Some(_)) => {
            // The height of the capitals this line STANDS on the baseline: the marks whose
            // own foot is the baseline's row. A face measures its capitals by a flat letter
            // — which is what every template here is framed by — while the few marks that
            // descend through the baseline (a `J`, a `Q`, a comma) reach further down than
            // any capital of the line does.
            let standing: Vec<f32> = kept
                .iter()
                .filter(|glyph| ((glyph.y1 + 1) as f32 - baseline).abs() < 1.0)
                .map(|glyph| glyph.height() as f32)
                .collect();
            // What the TALL marks of the line agree on, rather than the tallest of them:
            // the ninth decile is a capital's height on a line that holds one, and the
            // median of the marks standing near it is the height the line's flat capitals
            // really measure — a round letter overshoots them by a pixel at the size a page
            // is set at, and framing the line by that pixel measures every mark on it
            // against a capital height no letter of it has.
            let cap = super::quantile(&standing, 0.9)
                .map(|tall| {
                    let agreed: Vec<f32> = standing
                        .iter()
                        .copied()
                        .filter(|height| {
                            *height >= NEAR_CAP * tall && *height <= tall / NEAR_CAP
                        })
                        .collect();
                    super::quantile(&agreed, 0.5).unwrap_or(tall)
                })
                .or_else(|| super::quantile(&kept_heights, 0.9))
                .unwrap_or(0.0);
            if cap >= 1.0 {
                Line { baseline, cap }
            } else {
                band
            }
        }
        _ => band,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character of the bank is named as itself when the ink of its own face is what
    /// the recogniser is given: the comparison names a mark after the character it is drawn
    /// as, at the sizes a page is set at, including the sizes between two the bank holds
    /// templates at.
    #[test]
    fn a_glyph_of_a_face_is_named_as_the_character_it_draws() {
        // Sizes BETWEEN the rasters `OUTLINE_FACES` holds, so each row is matched against
        // templates whose stroke weight and counters are a size away from its own.
        for size in [19.0f32, 25.0, 31.0] {
            let face = outline_face(ttf_noto_sans::REGULAR, size);
            for ch in ('A'..='Z').chain('0'..='9') {
                let Some(mark) = face(ch) else {
                    panic!("case {ch:?} at {size}: the outline face must draw it");
                };
                let named = name_mark(&mark);
                assert_eq!(
                    named.map(|found| found.ch),
                    Some(ch),
                    "case {ch:?} at {size} pixels: a glyph must be named as the character it \
                     draws, got {:?}",
                    candidates(&mark)
                        .iter()
                        .map(|other| (other.ch, (other.score * 100.0) as i32))
                        .collect::<Vec<_>>()
                );
            }
        }
    }

    /// No two characters of one face are the same ink: each letter and digit, as every face
    /// of the bank draws it, agrees with its own character more than with any other, so the
    /// comparison the recogniser decides by separates the glyphs it is given rather than
    /// collapsing two of them into one answer.
    #[test]
    fn a_face_agrees_with_its_own_character_best() {
        let bank = bank();
        let named: Vec<&Glyph> = bank
            .iter()
            .filter(|candidate| candidate.ch.is_ascii_alphanumeric())
            .collect();
        assert_eq!(
            named.len(),
            62,
            "the bank must hold every ASCII letter and digit, got {:?}",
            named.iter().map(|candidate| candidate.ch).collect::<String>()
        );
        for candidate in &named {
            assert_eq!(
                candidate.faces.len(),
                FACES.len() + PIXEL_FACES.len() + OUTLINE_FACES.len() + 1,
                "case {:?}: every face must draw it",
                candidate.ch
            );
            for drawn in &candidate.faces {
                let drawn = &drawn.ink;
                let (mut best, mut best_ch) = (0.0f32, candidate.ch);
                for other in &named {
                    if other.ch == candidate.ch {
                        continue;
                    }
                    for other_drawn in &other.faces {
                        // Measured only as far as it can still be the closest of the other
                        // characters, which is all this asks of it: `best` is what it has to
                        // beat ([`Grid::best_shifted_above`]).
                        let scored = drawn.agreement_above(&other_drawn.ink, best);
                        if scored > best {
                            best = scored;
                            best_ch = other.ch;
                        }
                    }
                }
                let own = drawn.agreement_above(drawn, 0.0);
                assert!(
                    own > best,
                    "case {:?}: a face must agree with its own character ({own:.3}) more \
                     than with {best_ch:?} ({best:.3})",
                    candidate.ch
                );
            }
        }
    }
}
