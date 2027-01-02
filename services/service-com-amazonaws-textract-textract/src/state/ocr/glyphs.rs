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
//! What is NOT named at all is ink that is no character's: a character of every face is drawn
//! with STROKES, runs of ink a fraction of a capital across, so a mark whose ink stands clear of
//! the ground around it is a filled AREA — a patch of a picture, a solid shape — and is read as
//! nothing, however closely its grid happens to meet the characters a face lays the most ink
//! down for ([`solid_of`], [`drawn_as_an_area`]).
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
//! A counter the character closes and the mark does not enclose is detail a page's own rendering
//! may have taken away, so it costs that character half of one ([`STROKE_LOST`]) — unless the
//! mark's ink does not reach across that bowl at all. Ground running clear out of a letterform
//! over bands of the mark's own height ([`profile_of`], [`PROFILE_OPEN`]) is no counter a
//! rendering filled and no ring it broke, but a bowl the letterform is drawn OPEN, and the
//! character drawn around a closed one is charged for the whole of it
//! ([`Mark::counters_left_open`]): over a bank of a few dozen faces, SOME face's `O` meets the
//! ink of a `C` whose own face draws its terminals long more closely than any face's `C` does.
//!
//! The one shape those counts cannot tell apart is a STEM from a stem with ONE STROKE ACROSS
//! IT — a bare `l` from a `t` whose crossbar the page drew a pixel of its own raster either
//! side of the stem — since both are one unbroken stroke around no counter, and the crossbar
//! covers a fraction of a frame the blur spreads over the cells beside it. What separates
//! those is where the ink WIDENS along its own height ([`profile_of`]): ink carrying a stroke
//! beside its stem, clear of either end of it, is not the character a face cuts as a bare stem
//! there ([`drawing_the_marks_spur`]).
//!
//! The same case one level up is a BOWL from a bowl with a TAIL at its foot — an `O` from a `Q` —
//! and there the stroke moves as well as being small: a face sets that tail below the baseline
//! under the bowl, across the foot of it inside the capital height, or inside the counter, as it
//! chooses, while every measure taken over the two grids compares a mark with a cut where THAT CUT
//! lays its ink. What separates those is the bowl's own SYMMETRY ([`bowl_of`]): a ring drawn alone
//! reaches as far across in one direction from its counter's centre as in the direction opposite
//! it, whatever stress the face cuts it with, so ink reaching further at the FOOT of the bowl
//! carries a stroke there and is not the character a face cuts as a bare bowl
//! ([`drawing_the_marks_tail`]).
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
//! compared against all of them. What keeps the work per mark a small multiple of the bank's
//! size is that each template carries a BOUND on the agreement it could reach
//! ([`Mark::agreement_bound`], one number per cut): the templates are weighed in the order of
//! that bound, the closest [`CLOSE_LOOK`] of them are compared on the fine grid, and the walk
//! stops where the bound falls to what those have already reached — which drops no template
//! that could have been the answer. How many marks one page may hold is bounded by its caller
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

/// What the ink two characters are DRAWN APART by says about a mark.
///
/// TODO: this file belongs at
/// `src/state/ocr/glyphs/the_stroke_they_are_drawn_apart_by.rs`; see the note in it.
#[cfg(test)]
#[path = "glyphs/zz_diag_probe.rs"]
mod the_stroke_they_are_drawn_apart_by;

/// What the NARROWING of the comparison keeps.
///
/// TODO: this file belongs at `src/state/ocr/glyphs/narrowed_comparison.rs`; see the note in
/// it.
#[cfg(test)]
#[path = "zz_pixel_probe.rs"]
mod narrowed_comparison;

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

/// Which ground a mark's strokes ENCLOSE: ground open to the edge through a notch against ground
/// the character is drawn open.
#[cfg(test)]
mod notched_counters;

/// The bowl a letterform leaves OPEN against the counter another letterform closes.
///
/// TODO: this file belongs at `src/state/ocr/glyphs/open_bowls.rs`; see the note in it.
#[cfg(test)]
#[path = "zzz_thick_probe.rs"]
mod open_bowls;

/// Which of two characters the blurred grids left tied a mark is read as.
#[cfg(test)]
mod tied_readings;

/// Which character a mark that is a stem and ONE STROKE MORE is read as.
#[cfg(test)]
mod crossbarred_stems;

/// The TAIL a face draws against the bowl of a letterform, wherever it sets it.
#[cfg(test)]
mod bowls;

/// What the ink of each of the bank's own cuts carries BESIDE ITS STEM.
///
/// TODO: this file belongs at `src/state/ocr/glyphs/strokes_beside_a_stem.rs`; see the note in it.
#[cfg(test)]
#[path = "glyphs/stem_probe.rs"]
mod strokes_beside_a_stem;

/// What a mark's ink is made of, counted at every SIZE the same letterform is drawn at.
///
/// TODO: this file belongs at `src/state/ocr/glyphs/counted_at_every_size.rs`; see the note in it.
#[cfg(test)]
#[path = "glyphs/zztiedsweep.rs"]
mod counted_at_every_size;

/// Which character a mark whose ink is a BARE STEM is named, against the characters a face
/// draws with a MARK OF ITS OWN standing clear of that stem.
#[cfg(test)]
mod marks_drawn_clear_of_a_stem;

/// The same rule the other way about: ink that really does fall into two marks.
#[cfg(test)]
#[path = "glyphs/zzz_ell.rs"]
mod ink_drawn_in_two_marks;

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

/// How much of a mark's shorter side the GAP a ground region reaches the edge of that mark's box
/// through may cover for that ground to still be ground the mark's strokes ENCLOSE
/// ([`regions_of`]): about a sixth of it.
///
/// What it is FOR: a page's own rendering draws a stroke thinner than one pixel of its raster as
/// a row of nothing, so the stroke that closes a counter — the waist of a `B`, the bar of an `A`,
/// the spine of an `8` — comes out of a small raster with a gap in it, and the counter it closes
/// then opens onto the ground around the mark. That gap is no opening of the character: read as
/// one, a mark drawn around two counters is named the character drawn around one, which is the `D`
/// a `B` comes back as.
///
/// Where the line between the two sits: a character drawn legibly stands six or more pixels of its
/// raster to a side, so ONE row of it dropped covers no more than this — while the opening a
/// letterform is really drawn with reaches further even at the smallest raster a face is cut at,
/// where the mouth of a `c` is one pixel of a letter five tall. An opening of an ordinary
/// rendering — the mouth of a `C`, the top of a `U`, the foot of an `A` between its legs — is as
/// wide as the counter behind it and reaches far past this.
const EDGE_NOTCH: f32 = 0.15;

/// How many cells a mark's shorter side must be measured over for a notch to be told from an
/// opening the character is really drawn with at all ([`EDGE_NOTCH`]): enough that a notch covers
/// more than one cell of that side.
///
/// At a raster whose whole letter is a handful of pixels a face draws the mouth of a `C`, the
/// opening of a `G` and the gap a dropped stroke leaves as the same one pixel, and nothing about
/// the ink tells the two apart; a mark measured over fewer cells than this is therefore read as it
/// stands, with ground that reaches its edge at all taken for the ground around it.
const NOTCH_MEASURED: usize = 10;

/// How much of the most ink any cell of a grid carries a cell must carry to count as INKED when
/// that grid is measured for how SOLID its ink stands ([`solid_of`]): half, which is the middle
/// of a stroke rather than the cell its anti-aliased edge falls part way into.
const SOLID_CELL_INK: f32 = 0.5;

/// How much more of its own ink than the character's own cut a mark may lay down CLEAR OF ITS
/// OWN GROUND and still be read as that character ([`solid_of`], [`Mark::solid_apart`]).
///
/// A typeface draws a character with STROKES: runs of ink a fraction of a capital across, so
/// every cell of the frame its ink reaches stands within a cell of the ground around that
/// stroke, whatever size the page was drawn at and however heavy the weight it was set in. Ink
/// that stands further from its own ground than that is an AREA rather than a stroke — a filled
/// shape, a shadow, the dark part of a picture — and no face of the bank draws any character as
/// one, so such ink is not the character its grid happens to agree with however closely the two
/// overlap.
///
/// Where the line between the two sits: a cell of the frame covers a fraction of a capital
/// ([`FRAME_WIDE`] of them across [`FINE`] cells), so a stroke of any weight a face cuts reaches
/// one or two of them and leaves nothing clear of its own ground, while the smallest marks a
/// face really does draw as a small filled shape — the point of a full stop, the bar of a hyphen
/// — cover two or three cells on their shorter side and leave a cell or so of their own ink
/// clear. An area several cells across leaves most of its ink clear of its ground and stands
/// far past this.
const SOLID_APART: f32 = 0.2;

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

/// How differently wide a mark's ink and a character's cut may stand in one band of their own
/// height for free, in capital heights ([`Profile::apart`]).
///
/// A page's own rendering moves the ends of every row of ink it draws: anti-aliasing carries a
/// stroke a fraction of a pixel past where the outline laid it, a resampling spreads it further,
/// and a rasteriser rounds a stroke standing between two pixel columns out to both. A band or two
/// of a stroke's width of difference is that rendering, and the same letterform cut by two faces
/// differs by about as much again — so what is charged is the difference BEYOND it, which is a
/// band one of the two closes its bowl in and the other does not.
const PROFILE_ALIKE: f32 = 0.3;

/// How far a mark's width profile has to stand from a character's cut ([`Profile::apart`]) for
/// the mark's ink to stand CLEAR of a bowl that cut closes: about two bands of its own height at
/// a letter's width.
///
/// What it is FOR: a counter a character closes and a mark does not enclose is detail a page's
/// rendering may have taken away — a counter a pixel across fills in — and costs that character
/// half ([`STROKE_LOST`]). It is NOT, where the mark's ink does not even reach across the bowl:
/// the ground of such a mark runs clear out of the letterform over bands of its own height, which
/// is no counter the rendering filled and no ring it broke ([`regions_of`] counts a ring broken
/// over a notch as closed), but a bowl the letterform leaves OPEN. The character drawn around a
/// closed one then has to account for the whole of it.
const PROFILE_OPEN: f32 = 0.0625;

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
/// to BE that character rather than the other ([`told_apart`]): more than half of it, measured
/// against how much of the ink the two characters SHARE the mark carries.
///
/// Half, because that is what carrying the stroke IS: the share is already measured against the
/// page's own fidelity to the strokes the two characters share ([`carried_apart`]), so what a
/// page's rendering took away from the stroke it took from those strokes too and is divided out
/// — and a mark whose ink reaches over more than half of where one character alone draws is a
/// mark that carries that character's stroke, however thin the page drew it.
const CARRIES_THE_STROKE: f32 = 0.5;

/// How little of that ink a mark must carry for it to be the character drawn WITHOUT the stroke
/// ([`told_apart`]): under a quarter of it, which is the halo a page's rendering leaves beside a
/// stroke rather than the stroke itself.
///
/// Between the two the ink says nothing about which of the characters the page drew, and the
/// reading is left to the measures taken over the whole of either grid.
const CARRIES_NONE_OF_THE_STROKE: f32 = 0.25;

/// The least of the ink two characters SHARE a mark may be held to have carried when the share
/// of a STROKE it carries is measured against that ([`carried_apart`]).
///
/// A fifth: a mark sharing less of the ink both characters draw than that is hardly the ink of
/// either of them, and measuring a stroke against what little it does share would read any ink
/// at all as carrying every stroke of every character.
const LEAST_DRAWN: f32 = 0.2;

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

/// The weights and pixel sizes the SERIF outline face the bank's fifth family is taken from is
/// rasterised at.
///
/// A serif face is NO cut of a grotesque: its `C` and `S` carry bracketed serifs at both
/// terminals where the grotesque cuts a bare terminal, the bar and spur of its `G` all but close
/// the aperture a grotesque leaves wide open, its stems carry feet, and its strokes are
/// modulated — thick where the grotesque is even. Those are the very strokes that tell one round
/// letter from another, so a page set in a serif face and matched against grotesque templates
/// alone is read as the grotesque letter each of its letters is NEAREST: its `C` as a `G`, its
/// `G` as an `O`, its `K` as a `G`. Most printed documents — a statement, a contract, a book
/// page, a form's body text — are set in one, so the family is as much what a document is really
/// set in as the sans-serif beside it.
///
/// Held at a LADDER of rasters across the range a document's text is set at, for the reason
/// [`OUTLINE_FACES`] is: what anti-aliasing does to an outline is part of that glyph's shape at
/// that size. More coarsely than the sans-serif's ladder, since the bank is weighed against every
/// mark of every page and the serifs a cut carries are the same strokes at any two neighbouring
/// rasters.
///
/// The REGULAR cut alone: what this family is here for is the serif LETTERFORMS, which its
/// heavier cut draws the same way — while the widest cut the bank holds is also the hard bound
/// on what ink one character may measure ([`widest_glyph`]), and the `W` of a bold serif cut
/// stands half again as wide as its capitals, which would take that bound past the width of two
/// letters of an ordinary line and leave a pair whose ink runs together read as one character.
const SERIF_RASTERS: &[f32] = &[16.0, 22.0, 30.0, 44.0];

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
    /// How much of the ink standing in its frame — its own and its neighbours' — stands CLEAR
    /// OF THE GROUND around it, rather than within a cell of it: see [`solid_of`].
    solid: f32,
    /// How many SEPARATE strokes its ink falls into, and how many holes they enclose: see
    /// [`shape_of`].
    shape: Shape,
    /// How straight each of its two SIDES runs: see [`sides_of`].
    sides: Sides,
    /// How WIDE its ink stands band by band of its line's frame: see [`profile_of`].
    profile: Profile,
    /// How far its ink reaches across the COUNTER its strokes enclose, around that counter's own
    /// centre: see [`bowl_of`].
    bowl: Bowl,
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
    ///
    /// The counts alone cannot say whether the rendering really could have taken a counter away:
    /// the ink of the mark says that, and the whole of such a counter is charged where it could
    /// not ([`Mark::shape_apart`], [`Mark::counters_left_open`]).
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

/// What the ink AROUND a mark's own counter is like: see [`bowl_of`].
#[derive(Debug, Clone, Copy, Default)]
struct Bowl {
    /// Whether the ink was measured around a counter at all: false for ink that encloses no
    /// ground, and for ink measured over too few cells for the measure to say anything
    /// ([`BOWL_MEASURED`]).
    measured: bool,
    /// The most the ink reaches FURTHER across in one direction from that counter's own centre
    /// than in the direction opposite it, than the ring's own girth, and than the bowl a sixth of
    /// a turn away either way carries ([`BOWL_ARC`]), as a share of that girth: zero for a ring
    /// drawn alike on both sides of its centre, and a fraction of one for a ring carrying a stroke
    /// of its own in one direction.
    tail: f32,
    /// The same, in the CELLS the ink was measured over rather than as a share of the girth: what
    /// says that the ink standing there is a stroke at all and not the row a page's own rendering
    /// moved the edge of the ring by ([`BOWL_EDGE`]).
    cells: f32,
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

/// How WIDE a mark's ink stands band by band of its own height: see [`profile_of`].
#[derive(Debug, Clone, Copy, Default)]
struct Profile {
    /// The widest row of each band of the mark's own height, in capital heights, top band
    /// first; zero for a band the mark inks nothing in.
    bands: [f32; PROFILE],
    /// The same over the rows CLEAR OF EITHER END of the ink alone ([`SPUR_ENDS`]).
    inner: [f32; PROFILE],
    /// How wide the ink's own UPRIGHT stands, in capital heights: the median of its rows.
    upright: f32,
    /// What share of the ink's own rows stand no wider than that upright ([`SPUR`]): one for ink
    /// that is a bar, and a fraction for ink that is anything else.
    upright_rows: f32,
}

impl Profile {
    /// How far this ink's own width profile stands from `other`'s, in capital heights: how
    /// differently wide the two stand, band by band of their own height.
    ///
    /// Band by band of each ink's OWN height, which is how the bands are measured
    /// ([`profile_of`]), so an ink drawn at any size is held against a cut of any other: what
    /// is compared is WHERE down a letterform its ink widens, not how tall either stands.
    fn apart(&self, other: &Self) -> f32 {
        let apart: f32 = self
            .bands
            .iter()
            .zip(other.bands.iter())
            .map(|(ours, theirs)| ((ours - theirs).abs() - PROFILE_ALIKE).max(0.0))
            .sum();
        apart / PROFILE as f32
    }

    /// How far past this ink's own upright the band `at` of `bands` reaches, in capital heights:
    /// the stroke the ink carries BESIDE its upright there, and zero where it carries none.
    fn spur(&self, bands: &[f32; PROFILE], at: usize) -> f32 {
        bands
            .get(at)
            .map_or(0.0, |wide| (wide - self.upright).max(0.0))
    }

    /// Which bands of its own height this ink carries a STROKE OF ITS OWN beside its upright in:
    /// one bit per band, set where the band stands more than [`SPUR`] of a capital height wider
    /// than the upright does.
    fn spur_bands(&self) -> u16 {
        (0..PROFILE)
            .filter(|band| self.spur(&self.bands, *band) > SPUR)
            .fold(0u16, |held, band| held | 1 << band)
    }

    /// The same over the rows CLEAR OF EITHER END of the ink alone: the rows that reach no band
    /// within [`SPUR_ENDS`] of either end of it.
    ///
    /// Clear of the ends, because the end of a stem is where its own rendering widens it: a
    /// resampling flares the terminal of a stroke outwards over the row or two either side of it,
    /// a rasteriser rounds the first row or two of a one-pixel stem out to two pixels or three,
    /// and the strokes a face really cuts there — the serif of a capital i, the foot of a small l,
    /// the flag of a figure one, the bar of a `T`, the arm of an `L` — stand in those same rows.
    /// Ink at the very end of a stem therefore neither says that a mark carries a stroke of its
    /// own ([`Mark::carries_a_spur`]) nor accounts for one a mark carries along its middle
    /// ([`Profile::draws_the_strokes_of`]): what such ink is, is what the FACE that drew it says
    /// and the word the mark stands in settles ([`StemSet`], [`super::settle_stems`]). A crossbar
    /// stands clear of both ends — the stem of a `t` or an `f` rises above it and runs on below
    /// it — and that is the stroke this measure is about.
    fn inner_spur_bands(&self) -> u16 {
        // What a row has to stand clear of HERE is another letterform and not the page's own
        // rendering: the rows a rendering flares are the rows at either END of the ink, and this
        // measure leaves those out. So the bar is the narrower of the fixed share of a capital
        // height ([`SPUR`]) and the share of the ink's OWN UPRIGHT a stroke of a face reaches
        // past the stem it crosses ([`SPUR_PAST_UPRIGHT`]) — which is what a crossbar reaches at
        // the raster a page's own text is set at, where a stem is three pixels across and a
        // tenth of a capital height is three pixels too.
        let past = SPUR.min(SPUR_PAST_UPRIGHT * self.upright);
        (0..PROFILE)
            .filter(|band| self.spur(&self.inner, *band) > past)
            .fold(0u16, |held, band| held | 1 << band)
    }

    /// Whether this ink carries a stroke of its own, clear of either end of it, wherever `other`
    /// does: every band `other` carries one in is a band this ink carries one in, or a band
    /// within [`SPUR_REACH`] of one.
    ///
    /// ONE WAY ROUND, as what a mark's ink is MADE of is charged one way round
    /// ([`Shape::gained_over`]): a stroke the MARK carries beside its stem and a character is not
    /// drawn with is ink that character cannot account for, while a stroke the CHARACTER is drawn
    /// with and the mark does not carry is detail the page's own rendering takes away — a
    /// crossbar thinner than one pixel of the raster it was drawn at, a foot that fell under the
    /// floor that tells ink from ground.
    ///
    /// Whether a stroke stands there at all rather than HOW FAR it reaches: a face sets the
    /// crossbar of its `t`, the bar of its `T` and the arm of its `L` at its own proportions, and
    /// a page's own rendering takes a pixel off either end of each of them, so how far one reaches
    /// says which FACE cut it — which is what the grids and the widths already measure — while
    /// whether it is there at all says which CHARACTER was drawn.
    fn draws_the_strokes_of(&self, other: &Self) -> bool {
        let mut reach = self.inner_spur_bands();
        for _ in 0..SPUR_REACH {
            reach |= reach << 1 | reach >> 1;
        }
        other.inner_spur_bands() & !reach == 0
    }
}

impl Mark {
    /// Measure the ink `coverage` reports inside the rectangle `x0..=x1` by `y0..=y1`, in
    /// the frame `line` sets around it.
    fn measure(
        coverage: &impl Fn(isize, isize) -> f32,
        rect: (usize, usize, usize, usize),
        line: Line,
    ) -> Self {
        Self::measure_among(coverage, coverage, rect, line)
    }

    /// The same, with the ink of the page AROUND the mark stated separately from the mark's
    /// own: `coverage` is the ink of this mark alone and `among` the ink of everything standing
    /// in its frame, its neighbours included.
    ///
    /// Everything a mark is compared against a character by is measured off its OWN ink, since a
    /// frame reaches a capital's width either side of the mark it is around and a mark would
    /// otherwise be named after its neighbours ([`own_ink`]). The one exception is whether the
    /// ink is STROKES or an AREA ([`solid_of`]): what makes ink a stroke is the GROUND beside
    /// it, and ground is a property of the page rather than of the rectangle a mark was
    /// assigned. A sliver taken out of the middle of a filled patch is a bar inside its own
    /// rectangle and nothing but more of that patch on the page, so it is measured for this
    /// where it really stands.
    ///
    /// A template has no neighbours: the two are the same ink for every cut of the bank.
    fn measure_among(
        coverage: &impl Fn(isize, isize) -> f32,
        among: &impl Fn(isize, isize) -> f32,
        (x0, x1, y0, y1): (usize, usize, usize, usize),
        line: Line,
    ) -> Self {
        let own = own_ink(coverage, (x0, x1, y0, y1));
        let centre = (x0 + x1 + 1) as f32 / 2.0;
        let mut fine = [0f32; FINE * FINE];
        sample(&own, centre, line, FINE, &mut fine);
        let sharp = fine;
        let mut around = [0f32; FINE * FINE];
        sample(among, centre, line, FINE, &mut around);
        let solid = solid_of(&around);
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
        let shape = shape_of(coverage, (x0, x1, y0, y1));
        Self {
            sharp: Grid::of(sharp),
            // Saturating: a mark is the rectangle its own ink occupies, so the narrowest and
            // the shortest one there can be is a single pixel.
            width: (x1.saturating_sub(x0) + 1) as f32 / line.cap,
            height: (y1.saturating_sub(y0) + 1) as f32 / line.cap,
            top: (line.baseline - y0 as f32) / line.cap,
            mass: ink * sampled / (line.cap * line.cap),
            solid,
            sides: sides_of(coverage, (x0, x1, y0, y1), line.cap),
            profile: profile_of(coverage, (x0, x1, y0, y1), line.cap),
            // The ink around a counter is measured for ink that is a BOWL — one unbroken stroke
            // around one counter ([`Mark::is_a_bowl`]) — and for nothing else, so ink of any other
            // shape costs no rays at all: what a mark of another shape carries is what the counts,
            // the sides and the width profile already measure.
            bowl: if shape.strokes == 1 && shape.holes == 1 {
                bowl_of(coverage, (x0, x1, y0, y1))
            } else {
                Bowl::default()
            },
            shape,
            fine: Grid::of(fine),
        }
    }

    /// How far this mark's PROPORTIONS are from `other`'s: how wide and how tall each is,
    /// where each stands against its line's baseline, and how much ink each carries.
    ///
    /// What the closest FIGURE and the closest LETTER of a mark's class pair are found by
    /// ([`candidates`]): a figure and the letter it was cut from are one letterform at two
    /// proportions, so the pair the class comparison needs is the pair these four numbers rank.
    ///
    /// NOT what narrows the comparison: a mark's proportions are measured off its own ink, and
    /// a page's rendering moves them — a stroke that broke leaves a letter short, a resampling
    /// flares a terminal wider — so a character standing a hair further off on them than two
    /// score others is the character the page drew as readily as any of them. What narrows the
    /// comparison is a BOUND on the agreement itself ([`Mark::agreement_bound`]), which cannot
    /// drop a character that would have been the answer.
    fn proportion_distance(&self, other: &Self) -> f32 {
        (self.width - other.width).abs()
            + (self.height - other.height).abs()
            + 0.7 * (self.top - other.top).abs()
            + 0.3 * (self.mass - other.mass).abs()
    }

    /// The MOST this mark's ink can agree with `other`'s, whatever the two grids hold: the
    /// agreement of two grids that share every cell of the lesser of them.
    ///
    /// An agreement is twice the ink two grids SHARE over the ink they hold between them, and
    /// what they share is at most all of the lesser grid's ink — so this is an upper bound on
    /// every measure taken over the two grids here ([`Mark::agreement_above`],
    /// [`Mark::unshifted_agreement_above`], [`Mark::standing_agreement_above`]), the shifts
    /// included, since moving a grid over the frame never adds ink to it. Costing one number
    /// per cut, it is what lets the comparison leave a character out: a character whose ink
    /// cannot reach the agreement another has already reached cannot be the answer, however its
    /// strokes are laid out.
    fn agreement_bound(&self, other: &Self) -> f32 {
        let total = self.fine.ink + other.fine.ink;
        if total <= 0.0 {
            return 0.0;
        }
        2.0 * self.fine.ink.min(other.fine.ink) / total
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

    /// How far this mark's ink stands from `other`'s in what it is MADE of ([`shape_of`]), with
    /// the rest of a counter `other` closes that this mark's ink stands CLEAR of
    /// ([`counters_left_open`][Self::counters_left_open]).
    ///
    /// A counter the character closes and the mark does not enclose costs that character half
    /// ([`STROKE_LOST`]), because a page's rendering can take one away; where the mark's ink does
    /// not reach across that bowl at all, nothing took it and the character is charged for the
    /// whole of it.
    fn shape_apart(&self, other: &Self) -> f32 {
        (self.shape.apart(&other.shape) + (1.0 - STROKE_LOST) * self.counters_left_open(other))
            .min(MOST_SHAPE_APART)
    }

    /// What this mark's ink CARRIES that `other`'s does not, with the bowls `other` closes that
    /// this mark's ink stands clear of ([`PROFILE_OPEN`]).
    ///
    /// What the ink AS DRAWN is measured against ([`carried_apart_of`]): the strokes `other`
    /// carries and this mark does not are left out of it, since a page's rendering takes detail
    /// away from the characters it draws — but a bowl this mark's ink does not reach across is
    /// no detail of its own that a rendering took.
    fn carried_shape_apart(&self, other: &Self) -> f32 {
        (self.shape.gained_over(&other.shape) + self.counters_left_open(other))
            .min(MOST_SHAPE_APART)
    }

    /// How many counters `other` closes that this mark's ink stands CLEAR of, rather than
    /// leaving them to its own rendering: none at all where the two stand as wide as each other
    /// band by band of their own height ([`PROFILE_OPEN`]).
    fn counters_left_open(&self, other: &Self) -> f32 {
        if self.profile_apart(other) < PROFILE_OPEN {
            return 0.0;
        }
        (other.shape.holes.saturating_sub(self.shape.holes) as f32).min(MOST_SHAPE_APART)
    }

    /// How far this mark's ink stands from `other`'s in WHERE down its own height it widens:
    /// see [`profile_of`] and [`Profile::apart`].
    fn profile_apart(&self, other: &Self) -> f32 {
        self.profile.apart(&other.profile)
    }

    /// How much more of its own ink than `other` this mark lays down CLEAR OF ITS OWN GROUND
    /// ([`solid_of`]), and zero where it lays down no more of it than `other` does.
    ///
    /// ONE WAY ROUND, as what a mark's ink is MADE of is charged one way round
    /// ([`Shape::gained_over`]): ink that stands clear of its own ground is an AREA rather than
    /// a stroke, and no stroke of the character accounts for it — while a character whose own
    /// cut lays ink clear of its ground and a mark that does not is a page drawing that
    /// character's small filled shape thinner than the cut does, which is what every rendering
    /// of a page does to the ink it draws.
    fn solid_apart(&self, other: &Self) -> f32 {
        (self.solid - other.solid).max(0.0)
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

    /// Whether this mark's ink is STEM INK: one unbroken stroke around no counter, whose own
    /// upright stands narrow against its height ([`STEM_WIDTH`]) — with or without a stroke of
    /// its own beside it.
    ///
    /// The characters a face cuts that way are the bare stems and the stems it draws with ONE
    /// STROKE MORE — the crossbar of a `t` or an `f`, the bar of a `T`, the arm of an `L`, the
    /// hook of a `J`, the flag of a `1`, the shoulder of an `r` — and which of them such ink is,
    /// is what [`Profile`] separates. Measured off the ink's own UPRIGHT rather than off how wide
    /// it stands in all, since the stroke beside the stem is exactly what widens it: a `t` whose
    /// crossbar the page drew clearly is no less a stem and one stroke more than one whose
    /// crossbar it barely drew at all.
    fn is_stem_ink(&self) -> bool {
        self.shape.strokes == 1
            && self.shape.holes == 0
            && self.profile.upright > 0.0
            && self.profile.upright <= STEM_WIDTH * self.height
    }

    /// Whether this mark's ink is ONE UPRIGHT STROKE: stem ink that is the UPRIGHT itself in the
    /// greater part of its rows ([`MOSTLY_UPRIGHT`]).
    ///
    /// What the share of rows adds to [`Mark::is_stem_ink`]: ink drawn as a bowl, a spine or a
    /// diagonal — an `S`, a `C`, a `2` — is narrow in any one row as well, and it stands wider
    /// than its own median row over a good part of its height, so where such ink widens is its
    /// letterform and not a stroke beside a stem. What is asked of a MARK before its reading is
    /// taken off where its ink widens is therefore this, the stricter of the two.
    fn is_upright_stroke(&self) -> bool {
        self.is_stem_ink() && self.profile.upright_rows >= MOSTLY_UPRIGHT
    }

    /// Whether this mark's ink draws a stroke of its own beside its stem wherever `other`'s ink
    /// does ([`Profile::draws_the_strokes_of`]) — true of ink that is not stem ink
    /// ([`Mark::is_stem_ink`]) either way.
    ///
    /// Both have to be stem ink for the question to arise at all, because this is the one reading
    /// the characters a face draws as a stem are left to: a stem with one stroke beside it shares
    /// all but that stroke with a bare stem, and the stroke covers a fraction of the frame the
    /// blur spreads over the cells beside it, so nothing measured over the grids separates the
    /// two. Everything else about a mark — what it is MADE of, where it STANDS, how its SIDES run,
    /// and the grids themselves over the whole of either — already separates stem ink from ink of
    /// any other shape: what ink of another shape carries beside its own median row is the
    /// letterform itself, the waist of an `S`, the shoulders of an `m`, the bowl of a `b`, and
    /// reading a character off where ink like that widens takes it from a measure that was never
    /// about them.
    fn draws_the_strokes_of(&self, other: &Self) -> bool {
        !(self.is_stem_ink() && other.is_stem_ink())
            || self.profile.draws_the_strokes_of(&other.profile)
    }

    /// Whether this ink carries a STROKE OF ITS OWN beside its upright CLEAR OF EITHER END of it
    /// ([`Profile::inner_spur_bands`]).
    fn carries_a_spur(&self) -> bool {
        self.is_upright_stroke() && self.profile.inner_spur_bands() != 0
    }

    /// Whether this ink is a BARE STEM: stem ink with no stroke of its own beside it anywhere
    /// along it — the capital i, the small l, the figure one or the bar of a face that gives none
    /// of them a serif, a foot or a flag.
    fn is_bare_of_strokes(&self) -> bool {
        self.is_stem_ink() && self.profile.spur_bands() == 0
    }

    /// Whether this mark's ink is a BOWL: one unbroken stroke around one counter, measured over
    /// enough cells for the ink around that counter to be measured at all ([`bowl_of`]).
    ///
    /// The counts are the same ones every other reading is taken with ([`shape_of`]), so what is
    /// asked here is only whether the ink is a ring: a letterform drawn around two counters, one
    /// drawn as strokes that enclose none, and one a page's rendering broke into pieces are each
    /// read by the measures that are about them.
    fn is_a_bowl(&self) -> bool {
        self.bowl.measured && self.shape.strokes == 1 && self.shape.holes == 1
    }

    /// Whether this ink is a bowl carrying a STROKE OF ITS OWN in one direction from its counter's
    /// own centre: ink reaching further across the bowl there than in the direction opposite it by
    /// more than a share of the ring's own girth ([`TAIL`]) and by more than the row a rendering
    /// moves the edge of a stroke by ([`BOWL_EDGE`]).
    fn carries_a_tail(&self) -> bool {
        self.is_a_bowl() && self.bowl.tail > TAIL && self.bowl.cells > BOWL_EDGE
    }

    /// Whether this ink is a bowl drawn ALONE: a bowl carrying no such stroke in any direction
    /// around it.
    fn is_a_bare_bowl(&self) -> bool {
        self.is_a_bowl() && !self.carries_a_tail()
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

/// How much of the ink a grid holds stands CLEAR OF ITS OWN GROUND: the share of its inked
/// cells every one of whose eight neighbours is inked too.
///
/// What it measures is whether the ink is STROKES or an AREA. A typeface draws every character
/// it cuts with strokes a fraction of a capital across, and a cell of the frame covers a
/// fraction of a capital as well ([`FRAME_WIDE`] of them over [`FINE`] cells), so each cell such
/// a stroke inks has ground within a cell of it on one side or the other — at any size the page
/// was drawn at and in any weight it was set in, because the frame is scaled by the line's own
/// capitals. Ink that fills a patch several cells across has most of its cells surrounded by its
/// own ink instead, which is a filled shape and no character of any face.
///
/// Taken on the grid BEFORE it was blurred, since the blur spreads every stroke over the cells
/// beside it and would report the strokes of a character as ink standing clear of its ground.
/// Measured over the EIGHT neighbours, so ink that merely runs past a cell at a diagonal does
/// not enclose it. A cell at the edge of the grid has neighbours outside it, which hold no ink:
/// ink reaching the edge of the frame therefore stands against the ground beyond it, which is
/// the ground the mark's own rectangle bounds it with ([`own_ink`]).
///
/// Both sides of the comparison are measured this way, the marks of a page and the bank's own
/// cuts alike, so what the two are held apart by is how solidly each lays its ink down and not
/// which of them is a template ([`Mark::solid_apart`]).
fn solid_of(cells: &[f32; FINE * FINE]) -> f32 {
    let peak = cells.iter().copied().fold(0.0f32, f32::max);
    if peak <= 0.0 {
        return 0.0;
    }
    let floor = SOLID_CELL_INK * peak;
    let inked = |x: isize, y: isize| -> bool {
        (0..FINE as isize).contains(&x)
            && (0..FINE as isize).contains(&y)
            && cells[y as usize * FINE + x as usize] >= floor
    };
    let (mut ink, mut solid) = (0usize, 0usize);
    for y in 0..FINE as isize {
        for x in 0..FINE as isize {
            if !inked(x, y) {
                continue;
            }
            ink += 1;
            if (-1..=1).all(|down| (-1..=1).all(|across| inked(x + across, y + down))) {
                solid += 1;
            }
        }
    }
    if ink == 0 {
        0.0
    } else {
        solid as f32 / ink as f32
    }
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
/// the mark's own box is not one — unless it reaches it through a notch narrower than a stroke
/// ([`EDGE_NOTCH`]), which is the row a rendering drops out of the stroke that closes a counter
/// rather than an opening the character is drawn with. What a page's own ink gives is evidence
/// rather than a rule: a stroke that merged with its neighbour at the size the page was drawn at,
/// a counter that filled in, or a stroke that broke, costs its character a little
/// ([`SHAPE_APART`]) instead of ruling it out.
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
/// box is not one — unless it reaches it through a NOTCH ([`EDGE_NOTCH`]): a page's own
/// rendering draws a stroke thinner than one pixel of its raster as a row or two of nothing, so
/// the stroke that closes a counter is left with a gap in it, and reading that gap as an opening
/// of the character names a mark drawn around two counters as the character drawn around one.
/// Ground open to the edge over a gap that narrow, and mostly standing INSIDE the box rather
/// than along its edge, is ground the strokes enclose; a dent in the mark's own outline, which
/// is all edge and nothing behind it, is not.
fn regions_of(inked: &[bool], (wide, deep): (usize, usize)) -> (usize, usize) {
    // How many cells of an edge a gap may cover and still be a stroke the rendering dropped rather
    // than an opening the character is drawn with — none at all, where the mark is measured over
    // too few cells for the two to be told apart ([`NOTCH_MEASURED`]).
    let notch = if wide.min(deep) >= NOTCH_MEASURED {
        (EDGE_NOTCH * wide.min(deep) as f32) as usize
    } else {
        0
    };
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
            // the edge of the mark's box over more than a notch of it, where it is the ground
            // around the mark instead.
            let ink = inked[row * wide + column];
            let mut edge = 0usize;
            let mut size = 0usize;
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
                size += 1;
                if at_column == 0
                    || at_row == 0
                    || at_column + 1 == wide
                    || at_row + 1 == deep
                {
                    edge += 1;
                }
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
            let enclosed = edge == 0 || (edge <= notch && 2 * edge <= size);
            match (ink, enclosed) {
                (true, _) => strokes += 1,
                (false, true) => holes += 1,
                (false, false) => {}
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

/// How WIDE the ink inside `x0..=x1` by `y0..=y1` stands band by band of ITS OWN HEIGHT: the
/// widest ROW of each band, in capital heights, and how wide the ink's own UPRIGHT stands.
///
/// What it is FOR: the characters a face draws as a STEM AND ONE STROKE MORE — the crossbar of a
/// `t` or an `f`, the bar of a `T`, the arm of an `L`, the hook of a `J`, the flag of a `1`, the
/// shoulder of an `r` — are the bare stems plus ink in ONE band of the letter, and that stroke
/// covers a fraction of the frame the grids are compared on, which the blur that lets a stroke
/// landing half a cell off its template's still meet it spreads over the cells beside it
/// ([`TIED`]). Every measure taken over those grids therefore puts such a mark as near the bare
/// stem its ink is nearly all of as the character it was really drawn as — the nearer the shorter
/// the page's own rendering left that stroke. Where the ink WIDENS is what separates them, and it
/// separates them without leaning on how wide the mark stands in all, a measure that reads a stem
/// a rendering spread into a ramp as the character some face cuts that wide.
///
/// Measured off the PIXELS, row by row, against each row's own ink rather than against a fixed
/// level exactly as the sides are ([`sides_of`]) — and down at the level that tells a stroke from
/// the halo a resampling leaves beside one ([`HOLE_INK`]) rather than at the middle of a stroke,
/// because the stroke this is about is the one the page drew THINNEST: a crossbar one pixel tall
/// at the raster a page is set at arrives carrying a fraction of what the stem beside it carries,
/// and measured at the stem's own level it is not there at all. A rendering widens every row of a
/// stem by that same halo, and what each band is held against — the ink's own upright — carries
/// it too.
///
/// Banded over the ink's OWN HEIGHT rather than over the frame of its line, in the one case the
/// two differ: a line's baseline and capital height are read off the marks it carries
/// ([`line_of`]), so a mark sits in the frame within about a band of where the face that cut it
/// lays it, while a template sits in its own font's frame exactly. Over its own height a
/// crossbar stands a third of the way down the letter whatever either was drawn at, and a bar, an
/// arm or a hook at the end of it.
fn profile_of(
    coverage: &impl Fn(isize, isize) -> f32,
    (x0, x1, y0, y1): (usize, usize, usize, usize),
    cap: f32,
) -> Profile {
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
        return Profile::default();
    }
    let floor = HOLE_INK * peak;
    let deep = (y1 + 1 - y0) as f32;
    // Every row of the ink in turn: where in its own height it stands, and how wide it is.
    let mut measured: Vec<(usize, f32)> = Vec::new();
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
        measured.push((y, (last + 1 - first) as f32 / cap));
    }
    // The bands each ROW covers: a mark is measured over as many bands as a template is, whether
    // it stands sixteen rows tall or six, so one row of a mark drawn at the raster a page of small
    // text is set at covers two bands or three. Taking only the band a row's own centre falls in
    // would leave the bands between two rows EMPTY, and a stroke standing in a band the ink it is
    // compared against left empty is a stroke that meets nothing.
    // Which bands one ROW of the ink covers: a mark is measured over as many bands as a template
    // is, whether it stands sixteen rows tall or six, so one row of a mark drawn at the raster a
    // page of small text is set at covers two bands or three. Taking only the band a row's own
    // centre falls in would leave the bands between two rows EMPTY, and a stroke standing in a band
    // the ink it is compared against left empty is a stroke that meets nothing.
    let band_range = |y: usize| {
        (
            ((y - y0) as f32 / deep * PROFILE as f32) as usize,
            (((y + 1 - y0) as f32 / deep * PROFILE as f32).ceil() as usize)
                .saturating_sub(1)
                .min(PROFILE - 1),
        )
    };
    let fill = |held: &mut [f32; PROFILE], rows: &[(usize, f32)]| {
        for (y, wide) in rows {
            let (from, to) = band_range(*y);
            for band in held.iter_mut().take(to + 1).skip(from) {
                *band = band.max(*wide);
            }
        }
    };
    let mut bands = [0f32; PROFILE];
    fill(&mut bands, &measured);
    // And the same over the rows CLEAR OF EITHER END of the ink: the rows that reach no band
    // within [`SPUR_ENDS`] of either end of it. That is where a stroke beside a stem is a stroke
    // of the letterform rather than the end of the stem itself, and it is the ROWS that have to be
    // left out rather than the bands they fill, since the rows of a letter drawn at any raster
    // reach further than the band each of them is centred in.
    let mut inner = [0f32; PROFILE];
    let clear: Vec<(usize, f32)> = measured
        .iter()
        .copied()
        .filter(|(y, _)| {
            let (from, to) = band_range(*y);
            from >= SPUR_ENDS && to < PROFILE - SPUR_ENDS
        })
        .collect();
    fill(&mut inner, &clear);
    let mut rows: Vec<f32> = measured.iter().map(|(_, wide)| *wide).collect();
    // How wide the ink's own UPRIGHT stands: the median of its rows. A stem standing the height
    // of the letter is most of the rows of ink that is a stem and one stroke more, while the
    // stroke beside it — a crossbar, a bar, an arm, a hook, a flag — covers a few of them, so the
    // median is the stem whichever of those the mark carries and wherever it carries it. Taken
    // over the ROWS rather than over the bands, since a band at the end of a mark may hold one
    // row of a rounded terminal and nothing else.
    rows.sort_unstable_by(f32::total_cmp);
    let upright = rows.get(rows.len() / 2).copied().unwrap_or(0.0);
    // What share of the rows the upright itself accounts for: ink that is a stem and one stroke
    // more is a stem in all but the few rows that stroke covers, while ink drawn as a bowl, a
    // spine or a diagonal — an `S`, a `C`, a `2` — stands wider than its own median row over a
    // good part of its height and is no upright stroke at all ([`Mark::is_upright_stroke`]).
    let beside = rows.iter().filter(|wide| **wide > upright + SPUR).count();
    let upright_rows = if rows.is_empty() {
        0.0
    } else {
        1.0 - beside as f32 / rows.len() as f32
    };
    Profile {
        bands,
        inner,
        upright,
        upright_rows,
    }
}

/// How far the ink inside `x0..=x1` by `y0..=y1` reaches across the COUNTER its strokes enclose,
/// direction by direction around that counter's own centre, and the most it reaches further at the
/// FOOT of that bowl than in the direction opposite it ([`Bowl`]).
///
/// What it is FOR: a face draws its `Q` as the bowl of its `O` and a TAIL, and WHERE it sets that
/// tail is the FACE's — across the foot of the bowl, inside the capital height, or below the
/// baseline under it — while which letter the ink is, is the tail's being there at all. Every
/// other measure here compares a mark with a character's cut WHERE THAT CUT LAYS ITS INK: the
/// grids cell by cell, the counts of [`shape_of`] over the whole mark, the widths of
/// [`profile_of`] band by band of its height. So a page whose face sets that tail somewhere no
/// cut of the bank sets it carries a stroke every one of those measures reads as a hair of
/// difference in the ink the two letters SHARE — the bowl, which is the greater part of either —
/// and the letter drawn around the bare bowl wins on the strength of that bowl.
///
/// What tells the two apart without asking where the tail stands is the bowl's own SYMMETRY. A
/// ring drawn alone is drawn alike on both sides of its own centre, whatever stress the face cuts
/// it with: a face that draws its ring thick at the sides and thin at the top draws it thick at
/// both sides and thin at the foot as well, so the ink reaches as far across in one direction as
/// in the one opposite it. A tail stands on ONE side of that centre, the FOOT — and it stands
/// there whether the face lays it inside the counter, across the ring, or clear below it, since
/// all three reach further across the bowl in that direction than the ring alone does.
///
/// Measured off the PIXELS, as everything a mark carries outside the grid is, and bounded the same
/// way: a mark of any ordinary size is measured pixel by pixel and one as large as a page at one
/// pixel in every few ([`MAX_MARK_SAMPLES`]). The ray is counted in CELLS of that measurement and
/// the answer is a share of the ring's own girth, so the same letterform drawn at any size
/// measures alike. Both sides of the comparison are measured this way, the marks of a page and the
/// bank's own cuts alike.
fn bowl_of(
    coverage: &impl Fn(isize, isize) -> f32,
    (x0, x1, y0, y1): (usize, usize, usize, usize),
) -> Bowl {
    let (stride_x, stride_y) = (
        stride_over((x1 + 1 - x0) as f32, MAX_MARK_SAMPLES),
        stride_over((y1 + 1 - y0) as f32, MAX_MARK_SAMPLES),
    );
    let columns: Vec<usize> = (x0..=x1).step_by(stride_x).collect();
    let rows: Vec<usize> = (y0..=y1).step_by(stride_y).collect();
    let (wide, deep) = (columns.len(), rows.len());
    if wide.min(deep) < BOWL_MEASURED {
        return Bowl::default();
    }
    let ink: Vec<f32> = rows
        .iter()
        .flat_map(|y| {
            columns
                .iter()
                .map(move |x| stroke(coverage(*x as isize, *y as isize)))
        })
        .collect();
    let inked: Vec<bool> = ink.iter().map(|held| *held > 0.0).collect();
    let Some((centre_across, centre_down)) = counter_of(&inked, (wide, deep)) else {
        return Bowl::default();
    };
    // The ink at any point of the mark, the cells read as the samples they are: a ray does not
    // land on cell centres, and taking the cell it falls in would round every direction's own
    // measurement to a whole cell of the ring — which at the rasters a page of small text is set
    // at, where a ring stands two cells thick, is half the measure. Between the cells it is read
    // off the four around it, each for the share of the step it covers.
    let held_at = |across: isize, down: isize| -> f32 {
        if across >= 0 && down >= 0 && (across as usize) < wide && (down as usize) < deep {
            ink[down as usize * wide + across as usize]
        } else {
            0.0
        }
    };
    let ink_at = |across: f32, down: f32| -> f32 {
        let (left, top) = (across.floor(), down.floor());
        let (part_across, part_down) = (across - left, down - top);
        let (left, top) = (left as isize, top as isize);
        (1.0 - part_down)
            * ((1.0 - part_across) * held_at(left, top) + part_across * held_at(left + 1, top))
            + part_down
                * ((1.0 - part_across) * held_at(left, top + 1)
                    + part_across * held_at(left + 1, top + 1))
    };
    // How far the ink reaches across in each direction: the ink the ray from the counter's own
    // centre passes through, out to the far corner of the mark's box, in cells of the
    // measurement. The ink it passes through rather than the distance between the first of it and
    // the last, so a tail the page's own rendering left standing clear of the ring it belongs to
    // counts for the stroke it is while the ground between the two counts for nothing — and each
    // pixel for the ink it carries past the floor that tells ink from ground ([`stroke`]), so the
    // same letterform drawn crisply and drawn soft measures alike.
    let span = ((wide * wide + deep * deep) as f32).sqrt();
    let mut reach = [0f32; BOWL_RAYS];
    for (ray, reaches) in reach.iter_mut().enumerate() {
        let angle = std::f32::consts::TAU * ray as f32 / BOWL_RAYS as f32;
        let (across, down) = (angle.cos(), angle.sin());
        let mut step = 0f32;
        while step <= span {
            let (at_across, at_down) = (centre_across + across * step, centre_down + down * step);
            // A ray that has left the mark's own box has left it for good, the box being a
            // rectangle and the ray starting inside it: there is no ink of this mark further out,
            // so the walk stops there rather than at the far corner. A cell of margin, since the
            // ink at the last step is read off the cells around it.
            if at_across < -1.0
                || at_down < -1.0
                || at_across > wide as f32
                || at_down > deep as f32
            {
                break;
            }
            *reaches += ink_at(at_across, at_down) * BOWL_STEP;
            step += BOWL_STEP;
        }
    }
    // The girth the ring itself stands at: the middle of those, which is the ring wherever the tail
    // is, since a tail covers a direction or two of the two dozen and the ring covers the rest.
    let mut girths = reach;
    girths.sort_unstable_by(f32::total_cmp);
    let girth = girths[BOWL_RAYS / 2];
    if girth <= 0.0 {
        return Bowl::default();
    }
    // What the ink carries on ONE side of that centre: how far it reaches past the direction
    // opposite it AND past the ring's own girth, whichever is the less of the two.
    //
    // Past the direction OPPOSITE it, because that is what leaves the face's own modulation out:
    // a face draws its ring thick at the sides and thin at the top and foot, so a direction
    // reaching further than the girth says how that face cuts its ring, while a direction reaching
    // further than the one facing it says a stroke stands on that side of the bowl alone.
    //
    // And past the GIRTH as well, because a page's rendering takes ink AWAY and adds none: a
    // stroke of the ring that broke, or a terminal that fell under the floor telling ink from
    // ground, leaves the direction FACING the gap reaching further than the gap's own — which is
    // ink the ring is missing on one side and not a stroke it carries on the other.
    let excess = |ray: usize| -> f32 {
        let opposite = reach[(ray + BOWL_RAYS / 2) % BOWL_RAYS];
        (reach[ray] - opposite).min(reach[ray] - girth)
    };
    // And the stroke itself: what the FOOT of the bowl carries over and above what the bowl
    // carries AROUND it, a sixth of a turn away either way ([`BOWL_ARC`]).
    //
    // Over and above what the bowl carries AROUND it, because a stroke of a letterform stands
    // against a PART of a bowl: a face cuts a tail about as thick as the ring it crosses, which
    // from the middle of the counter covers a direction or two of the two dozen and leaves the
    // rest of the bowl as the ring draws it.
    //
    // At the FOOT of the bowl, because that is where a face sets the stroke a bowl carries: the
    // tail of a `Q` stands at the foot of its ring whatever the face — below the baseline under
    // it, across the foot of it inside the capital height, or inside the counter — and no face
    // sets one at the side of a bowl or over it. What stands at the SIDE of a mark's bowl is
    // another letterform, the flat side of a `D` standing the height of the letter, or the ink of
    // the mark set BESIDE this one: a page that sets its letters tight enough to touch leaves a
    // sliver of the next letter's own stroke inside this one's box, and it stands where the next
    // letter stands, which is beside this one and not under it.
    //
    // A QUARTER TURN either side of straight down, since how far round the foot a face carries
    // that tail is the face's own.
    let tail = (BOWL_RAYS / 8..=3 * BOWL_RAYS / 8)
        .map(|ray| {
            let around = excess((ray + BOWL_RAYS - BOWL_ARC) % BOWL_RAYS)
                .max(excess((ray + BOWL_ARC) % BOWL_RAYS))
                .max(0.0);
            excess(ray) - around
        })
        .fold(0.0f32, f32::max);
    Bowl {
        measured: true,
        tail: tail / girth,
        cells: tail,
    }
}

/// The centre of the largest COUNTER the ink of a `wide` by `deep` grid of inked cells encloses:
/// the mean of that ground region's own cells, in cells. `None` where the ink encloses no ground
/// at all.
///
/// Ground counts as ENCLOSED by the measure [`regions_of`] counts a counter by — ground reaching
/// the edge of the mark's own box is the ground around it, unless it reaches it through a notch
/// narrower than a stroke ([`EDGE_NOTCH`]) — so the counter centred on here is the one that
/// module's counts already report. The region's own cells are what this needs and those counts do
/// not carry, which is why the walk stands on its own.
fn counter_of(inked: &[bool], (wide, deep): (usize, usize)) -> Option<(f32, f32)> {
    let notch = if wide.min(deep) >= NOTCH_MEASURED {
        (EDGE_NOTCH * wide.min(deep) as f32) as usize
    } else {
        0
    };
    let mut taken = vec![false; inked.len()];
    let mut largest: Option<(usize, f32, f32)> = None;
    let mut reached: Vec<(usize, usize)> = Vec::new();
    for row in 0..deep {
        for column in 0..wide {
            if taken[row * wide + column] || inked[row * wide + column] {
                continue;
            }
            taken[row * wide + column] = true;
            reached.push((column, row));
            let (mut size, mut edge) = (0usize, 0usize);
            let (mut across, mut down) = (0f32, 0f32);
            // Over the FOUR neighbours of a blank cell, as [`regions_of`] counts ground, so two
            // counters that touch at a corner stay two.
            while let Some((at_column, at_row)) = reached.pop() {
                size += 1;
                across += at_column as f32;
                down += at_row as f32;
                if at_column == 0 || at_row == 0 || at_column + 1 == wide || at_row + 1 == deep {
                    edge += 1;
                }
                for (step_column, step_row) in [(-1i32, 0i32), (0, -1), (0, 1), (1, 0)] {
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
                    if !inked[cell] && !taken[cell] {
                        taken[cell] = true;
                        reached.push((next_column as usize, next_row as usize));
                    }
                }
            }
            let enclosed = edge == 0 || (edge <= notch && 2 * edge <= size);
            if enclosed && largest.is_none_or(|(held, _, _)| size > held) {
                largest = Some((size, across / size as f32, down / size as f32));
            }
        }
    }
    largest.map(|(_, across, down)| (across, down))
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
                    .copied()
                    .chain(
                        SERIF_RASTERS
                            .iter()
                            .map(|size| (dejavu::serif::regular(), *size)),
                    )
                    .map(|(face, size)| outline_face(face, size)),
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
/// 1. a BOUND on the agreement each character could reach ([`Mark::agreement_bound`]), over
///    the whole bank, which costs one number per face and says in which order the characters
///    are worth measuring at all;
/// 2. the grids themselves, cell against cell, over every face of those characters in that
///    order, which keeps the [`CLOSE_LOOK`] closest and stops where the bound can no longer
///    reach them;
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

/// The character the mark `glyph` is drawn with among the characters the bank draws in NO MORE
/// SEPARATE MARKS than this ink falls into, measured exactly as [`recognise`] measures it.
///
/// What it is for: see [`drawn_in_marks_the_ink_does_not_carry`] and [`super::settle_dots`] —
/// the reading for a mark whose ink is a bare stem on a line whose own rendering kept the marks
/// its face draws clear of a stem. `None` where the ink agrees with none of those characters
/// well enough to be read at all.
pub(super) fn recognise_as_drawn(ink: &Ink, glyph: &GlyphBox, line: Line) -> Option<Named> {
    let mark = measured(ink, *glyph, line, &|_, _| true)?;
    let found: Vec<Candidate> = candidates(&mark)
        .into_iter()
        .filter(|candidate| !drawn_in_marks_the_ink_does_not_carry(&mark, candidate))
        .collect();
    named_from(&mark, &found, None)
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
    // Whether the ink is STROKES or an AREA is measured over the page's own ink around the
    // mark rather than over the rectangle it was assigned ([`Mark::measure_among`]).
    let among = |x: isize, y: isize| ink.coverage(x, y);
    Some(Mark::measure_among(
        &page,
        &among,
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
    SHAPE_APART * mark.carried_shape_apart(cut) + STANDS_APART * mark.stands_apart(cut)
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
///
/// What DOES unseat it on such a hair is a character standing ahead of it on BOTH measures: the
/// agreement the naming is scored by, and the ink as each character is really drawn. Nothing
/// measured here then puts the held character ahead, and what held it there is the place a
/// narrowing step that is not the measure the answer is scored by happened to give it — the
/// shortlist is ranked on a coarse measure of the grids as they stand, so reading it as evidence
/// names one character for another over the order that step happened to leave them in, which is
/// how a mark drawn around two counters comes back as the character drawn around one.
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
            // of a cell two renderings of ONE letterform differ by ([`ALIKE_SHARP`]), or where
            // that character stands ahead on the agreement the naming is scored by and is no
            // further from the ink as drawn either. A hair either way is where the page's own
            // rendering laid the strokes the two characters SHARE, which is most of either grid
            // and says nothing about which of them the page drew; reading it as evidence hands
            // the answer to a rounding — and so does leaving a character ahead on both measures
            // behind the one the narrowing happened to hold first.
            Some(held) => match told_apart(mark, candidate, held) {
                Some(Ordering::Greater) => true,
                Some(_) => false,
                None => {
                    sharp > sharpest + ALIKE_SHARP
                        || (candidate.score > held.score && sharp >= sharpest)
                }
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
    // Every pair of characters but the pairs that are ONE LETTERFORM at two proportions is told
    // apart this way, and ink that is nothing but a BARE STEM is told apart from nothing at all.
    //
    // A figure and the letter it was cut from — a `0` and an `O`, a `5` and an `S`, a `6` and a
    // `G` ([`CUT_FROM_ONE_LETTERFORM`]) — are one letterform at two proportions, so the ink the
    // one lays down and the other does not is the proportion rather than a stroke: which of the
    // two such a mark is, is the width's to say ([`set_apart`]) and the word's ([`Alike`]), and
    // this has nothing to add to it. Every other pair differs by STROKES, whichever class each
    // of the two belongs to — the counters an `8` closes that an `S` leaves open, the bar of a
    // `7` against the arm of a `T` — and whether the mark carries them is evidence about which
    // of the two the page drew exactly as it is for two letters.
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
        || one_letterform(one.ch, other.ch).is_some()
        || for_the_word
    {
        return None;
    }
    // Which of the two the mark is, where ONE of them draws ink the other does not: the
    // character with the stroke where the mark carries more than half of it, and the character
    // without it where the mark carries next to none.
    let carries = |share: f32| match () {
        () if share > CARRIES_THE_STROKE => Some(Ordering::Greater),
        () if share < CARRIES_NONE_OF_THE_STROKE => Some(Ordering::Less),
        () => None,
    };
    let (carried_one, carried_other) = carried_apart(mark, one, other)?;
    match (carried_one, carried_other) {
        // One character is the other AND A STROKE MORE: the mark is that character where it
        // carries the stroke, and the other where it does not.
        (Some(one), None) => carries(one),
        (None, Some(other)) => carries(other).map(Ordering::reverse),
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
    // The mark's own ink that the strokes BOTH characters draw do NOT account for, cell by
    // cell, where the two cuts stand against it — and how faithfully the page drew those
    // shared strokes.
    //
    // The mark's whole ink cannot stand for a stroke only one of the two characters draws. Most
    // of either grid is the ink the two share — the bowl under the tail of a `Q`, the stem and
    // bowl under the waist of a `B`, the arc either side of the bar of a `G` — and that ink
    // lies a cell or less from where the stroke one of them draws alone lies, so a search that
    // lets the stroke stand a cell from where the face lays it finds the mark's SHARED ink
    // under it and reports a stroke the page never drew. What is measured against the stroke is
    // therefore what those shared strokes LEAVE OVER: a mark drawn without the stroke leaves
    // nothing over where it would stand.
    //
    // And the share of it is measured against how much of the SHARED ink the mark carries,
    // because a page's own rendering takes part of every stroke away — a thin one breaks, an
    // edge falls under the floor that tells ink from ground, a segmentation that cut a letter
    // off its neighbour takes part of the stroke with it — and it takes that part away from the
    // strokes the two characters share as much as from the one only one of them draws.
    let mut residual = [0f32; FINE * FINE];
    let mut common_ink = 0.0f32;
    let mut common_carried = 0.0f32;
    for row in 0..FINE {
        for column in 0..FINE {
            let common =
                laid(cut_one, row, column, shift).min(laid(cut_other, row, column, shift));
            residual[row * FINE + column] =
                (mark.sharp.cells[row * FINE + column] - common).max(0.0);
            common_ink += common;
            common_carried += mark.sharp.cells[row * FINE + column].min(common);
        }
    }
    // The share of the common ink the mark carries, never taken for less than [`LEAST_DRAWN`]:
    // a mark sharing less of it than that is hardly the ink of either character, and dividing
    // by what little it does share would read any ink at all as carrying every stroke.
    let drawn = if common_ink > 0.0 {
        (common_carried / common_ink).clamp(LEAST_DRAWN, 1.0)
    } else {
        1.0
    };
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
        // BOTH characters draw, the terminals of a `C` either side of the bar of a `G`, which
        // is why only what those strokes leave over is measured against it (`residual`).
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
                        carried += residual[row * FINE + column]
                            .min(only[at_row as usize * FINE + at_column as usize]);
                    }
                }
                carried
            })
            .fold(0.0f32, f32::max);
        Some((carried / apart / drawn).min(1.0))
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

/// Whether the bank draws the character `held` with a MARK OF ITS OWN standing clear of the rest
/// of it: ink falling into more than one separate mark in most of the faces that cut it.
///
/// A property of the CHARACTER rather than of one cut of it, over the bank's own faces: a face
/// cuts `i` and `j` as a stem and the dot above it, and the faces that cut them as one unbroken
/// mark are the rasters so small that the dot meets its own stem — which is how the character is
/// drawn at that raster and not how it is drawn. Taken over most of the faces, the answer is the
/// letterform's.
fn drawn_with_a_mark_of_its_own(held: usize) -> bool {
    let faces = &bank()[held].faces;
    let apart = faces
        .iter()
        .filter(|cut| cut.ink.shape.strokes > 1)
        .count();
    apart * 2 > faces.len()
}

/// Whether the character `candidate` is drawn with a MARK OF ITS OWN standing clear of its stem
/// where the mark's own ink is a BARE STEM: the dot of an `i` or of a `j`, against a page that
/// drew one unbroken stroke and nothing else.
///
/// What it is FOR: a bare stem and the stem of an `i` lay their ink in the same cells of the
/// frame whenever the capital height that frame is scaled by stands a little above the line's
/// own — which is what a line of nothing but small letters measures, having no capital on it to
/// measure and its ASCENDERS to measure instead ([`line_of`]). The one cell of difference left
/// between the two characters is then the dot: a mark of a cell or two that the blur spreads
/// over the cells beside it, that the measure settling a tie leaves out altogether
/// ([`carried_apart_of`]) and that the shape counts charge half of a stroke for
/// ([`STROKE_LOST`]), because a page's own rendering takes detail away from the characters it
/// draws. So every measure taken over the two grids puts such a mark as near the character drawn
/// with a dot as the characters really cut as that bare stem, and the hair between them says
/// where the page laid its stem rather than which character it drew.
///
/// Whether the page's rendering really could have taken that dot away is not this measure's to
/// answer — a dot that merged with its own stem leaves ink shaped exactly like a bare stem — and
/// it is answered where the evidence for it is, on the LINE the mark stands on: a line is set in
/// one face at one size by one renderer, so a rendering that kept the dot of one letter of it
/// kept them all ([`super::settle_dots`]).
fn drawn_in_marks_the_ink_does_not_carry(mark: &Mark, candidate: &Candidate) -> bool {
    mark.is_bare_stem() && drawn_with_a_mark_of_its_own(candidate.held)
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
    // And the ink has to be STROKES, which is what every character of every face is drawn with:
    // a mark that lays its ink down clear of its own ground where the character it was named is
    // drawn with strokes is a filled AREA, and no closeness of the two grids accounts for it
    // ([`drawn_as_an_area`]).
    if drawn_as_an_area(mark, &best) {
        return None;
    }
    // Where the mark's ink carries a STROKE OF ITS OWN beside its stem and the character it was
    // named is cut as a bare stem there, the character that draws that stroke
    // ([`drawing_the_marks_spur`]).
    let best = drawing_the_marks_spur(mark, named, &best).unwrap_or(best);
    // And where it carries one against its BOWL and the character it was named is cut as that
    // bowl drawn alone, the character that draws that stroke — wherever the face that named the
    // mark happens to set it ([`drawing_the_marks_tail`]).
    let best = drawing_the_marks_tail(mark, named, &best).unwrap_or(best);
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
        // Whether this ink really does carry a MARK OF ITS OWN clear of the rest of it, as the
        // LETTER it was named is drawn with one: what says the page's own rendering KEPT the
        // marks its face draws clear of a stem ([`super::settle_dots`]).
        //
        // A LETTER drawn in more than one mark is a stem and the dot above it, which is the very
        // mark that reading is about. The points of a colon, the bars of an equals sign and the
        // marks of any other punctuation a face draws in two stand clear of each other by more
        // than a dot stands clear of its own stem, so a rendering that kept those says nothing
        // about whether it kept a dot.
        drawn_apart: mark.shape.strokes > 1
            && best.ch.is_ascii_alphabetic()
            && drawn_with_a_mark_of_its_own(best.held),
        // And whether the reading rests on a character drawn with one where this ink is a bare
        // stem — as the character it was NAMED, or as the LETTER it offers the word it stands in
        // ([`Named::letter`]), which is what an open reading inside a word is settled as
        // ([`super::settle_stems`]). Either way it is the line's rendering that settles it
        // ([`drawn_in_marks_the_ink_does_not_carry`], [`super::settle_dots`]).
        named_apart: drawn_in_marks_the_ink_does_not_carry(mark, &best)
            || letter.is_some_and(|offered| {
                named.iter().any(|candidate| {
                    candidate.ch == offered
                        && drawn_in_marks_the_ink_does_not_carry(mark, candidate)
                })
            }),
    })
}

/// Whether a mark's ink is a filled AREA where the character it was named is drawn with
/// STROKES: ink standing further clear of its own ground than any cut of that character's does
/// ([`solid_of`], [`SOLID_APART`]).
///
/// What it is FOR: a frame carrying no text at all still carries ink — the dark part of a
/// picture, a filled shape, a shadow — and that ink falls into marks of its own exactly as a
/// page's characters do. Measured over the whole of either grid, such a mark can agree closely
/// with the characters a face lays the most ink down for: a filled patch covers the cells the
/// strokes of an `M`, an `N`, a `W` or a `#` ink and the ground between them alike, and twice
/// the ink shared over the ink both hold is high for any ink that merely COVERS a character's.
/// What separates them is not how much of the character's ink the mark carries but what the
/// mark's own ink is: a stroke stands against ground within a cell of it, an area does not.
///
/// Held against the character's OWN cuts rather than against a figure of its own, because the
/// bank itself holds characters a face draws as a small filled shape — the point of a full
/// stop, the bar of a hyphen, the stem of a bar drawn heavy — and a mark that is the ink of one
/// of those is that character. Over EVERY face that cuts the character: a page is set in one
/// face and the bank holds a few dozen, so what is asked is whether any face draws this
/// character with ink this solid, not whether the one face whose blurred grid the mark happened
/// to meet best does.
fn drawn_as_an_area(mark: &Mark, best: &Candidate) -> bool {
    let drawn = bank()[best.held]
        .faces
        .iter()
        .map(|cut| mark.solid_apart(&cut.ink))
        .fold(f32::INFINITY, f32::min);
    drawn > SOLID_APART
}

/// Which of `named` a mark that carries a STROKE OF ITS OWN beside its stem is, where the
/// character it was named does not draw that stroke: the character the ink agrees with best of
/// those whose own cut DOES draw it. `None` where the reading already accounts for the mark's
/// ink, or where no character of the bank draws the stroke the mark carries.
///
/// What it is FOR: a face draws its capital i, its small l, its figure one and its bar as one
/// bare stem but for a serif, a foot or a flag at the END of that stem, and it draws its `t` and
/// its `f` as that same stem with ONE STROKE MORE ACROSS IT. That crossbar covers a fraction of
/// the frame the grids are compared on, and the blur that lets a stroke landing half a cell off
/// its template's still meet it spreads that fraction over the cells beside it ([`TIED`]): every
/// measure taken over the grids therefore puts such a mark as near the bare stem its ink is
/// nearly all of as the character it was really drawn as — the nearer the shorter the page's own
/// rendering left the stroke, and nearer still once the mark is held back for standing a hair
/// shorter or carrying a hair more ink than the cut. So a page that draws a crossbar a pixel of
/// its own raster either side of a stem comes back with the character the page never drew, and
/// the word the mark stands in cannot recover it: a bare stem inside a word is read as the letter
/// its ink is nearest ([`super::settle_stems`]), which is the bare stem again.
///
/// Where the mark's ink WIDENS is what separates them ([`profile_of`]), and it separates them
/// without leaning on how wide the mark stands in all — a measure that reads a stem a rendering
/// spread into a ramp as whichever character some face cuts that wide. A character whose cut is a
/// bare stem where the mark carries a stroke of its own does not account for that ink, however
/// much of the rest of the mark it accounts for, exactly as a character drawn around one counter
/// does not account for a mark drawn around two ([`Shape::gained_over`]).
///
/// What this moves and nothing else. The mark's own ink has to be ONE UPRIGHT STROKE carrying a
/// stroke clear of either end of it ([`Mark::carries_a_spur`]), which is the one case the grids
/// cannot settle. The character it was named has to be cut as a BARE STEM
/// ([`Mark::is_bare_of_strokes`]): a character whose cut draws a stroke beside its own stem
/// accounts for the mark's, and how far either reaches is the FACE's, which the grids and the
/// widths already measure. And the character it moves to has to be STEM INK that draws the stroke
/// where the mark carries it, a LETTER OR FIGURE, and to agree with the ink at all
/// ([`MIN_MATCH`]). A mark whose rendering left nothing but the bare stem carries no stroke to
/// account for and is read as it stands — which of the stems it is, is then the face's to say and
/// the word's ([`StemSet`], [`super::settle_stems`]).
///
/// Measured against the cut of each character's OWN closest face, the one whose ink the mark
/// agreed with ([`agreed_against`]): a stroke beside a stem is a property of the LETTERFORM, so
/// what the mark is held against is the face that drew it rather than whichever face of the bank
/// happens to cut that character with a serif.
fn drawing_the_marks_spur(
    mark: &Mark,
    named: &[Candidate],
    best: &Candidate,
) -> Option<Candidate> {
    if !mark.carries_a_spur() {
        return None;
    }
    let cut_of = |candidate: &Candidate| -> Option<&'static Mark> {
        let face = candidate.face?;
        bank()[candidate.held]
            .faces
            .iter()
            .find(|cut| cut.face == face)
            .map(|cut| &cut.ink)
    };
    // Whether the character the mark was named is cut as a BARE STEM where the mark carries a
    // stroke of its own: ink that character's own strokes do not account for. A character cut as
    // anything but ONE UPRIGHT STROKE is not this case at all — what a mark is against ink of
    // another shape is the grids' to say — and neither is one whose cut draws a stroke beside its
    // stem: how far a crossbar, a bar or an arm reaches is the FACE's, and the grids and the
    // widths already measure it.
    if cut_of(best).is_none_or(|cut| !cut.is_bare_of_strokes()) {
        return None;
    }
    named
        .iter()
        .copied()
        .filter(|candidate| {
            candidate.score >= MIN_MATCH
                // A LETTER OR FIGURE, and never one of the bare STEMS. The words of a page are
                // set with letters and figures, and which of the bare stems a mark is, is the one
                // question the ink of a single mark cannot answer at all ([`StemSet`]): reading a
                // mark that carries a stroke of its own as another of the stems leaves it exactly
                // where it stood — open, for the word to settle as the bare stem again.
                && candidate.ch.is_ascii_alphanumeric()
                && !STEMS.contains(&candidate.ch)
                && cut_of(candidate)
                    .is_some_and(|cut| cut.is_stem_ink() && cut.draws_the_strokes_of(mark))
        })
        .reduce(|held, found| if found.score > held.score { found } else { held })
}

/// Which of `named` a mark that carries a STROKE OF ITS OWN against its BOWL is, where the
/// character it was named is cut as that bowl drawn ALONE: the character the ink agrees with best
/// of those whose own cut draws a stroke against the same bowl. `None` where the reading already
/// accounts for the mark's ink, or where no character of the bank draws one.
///
/// What it is FOR: a face draws its `Q` as the bowl of its `O` and a TAIL, and WHERE it sets that
/// tail is the face's own — across the foot of the bowl, inside the capital height, or clear below
/// the baseline under it. Every measure taken over the two grids compares the mark with a cut
/// WHERE THAT CUT LAYS ITS INK, so a page whose face sets that tail where no cut of the bank sets
/// it is held against cuts that draw the tail somewhere the page draws ground and ground where the
/// page draws the tail: the stroke then counts AGAINST the letter that has it, twice over, while
/// the letter drawn around the bare bowl is met by the whole of the mark's own ring — which is the
/// greater part of either grid. So the page comes back with the letter it never drew, and nothing
/// downstream recovers it: the word the mark stands in is read off the characters its own ink
/// named.
///
/// Where the mark's ink reaches further across its bowl on one side of that bowl's own centre than
/// on the side opposite it is what separates them ([`bowl_of`]), and it separates them without
/// asking where the tail stands: a ring drawn alone is drawn alike on both sides of its centre
/// whatever stress the face cuts it with, and a character cut as that bare ring does not account
/// for a stroke standing against it, however much of the rest of the mark it accounts for — exactly
/// as a character cut as a bare stem does not account for the crossbar a mark carries
/// ([`drawing_the_marks_spur`]) and a character drawn around one counter does not account for a
/// mark drawn around two ([`Shape::gained_over`]).
///
/// What this moves and nothing else. The mark's ink has to be a BOWL — one unbroken stroke around
/// one counter — carrying such a stroke ([`Mark::carries_a_tail`]), and the character it was named
/// has to be cut as that bowl drawn ALONE ([`Mark::is_a_bare_bowl`]): a cut that draws a stroke of
/// its own against its bowl accounts for the mark's, and WHERE either sets it is the face's, which
/// the grids already measure. The character it moves to has to be cut as a bowl carrying one too,
/// to be a LETTER OR FIGURE, to agree with the ink at all ([`MIN_MATCH`]), and to be the character
/// it was named AND A STROKE MORE — the ink the one cut draws and the other does not, measured in
/// one face ([`carried_apart`]), standing on the moved-to character's side alone. Two letterforms
/// that each draw ink the other does not are two letterforms, and which of those a mark is, is what
/// the grids, the ink as each is drawn and how straight their sides run already measure.
///
/// Measured against the cut of each character's OWN closest face, the one whose ink the mark
/// agreed with ([`agreed_against`]): a tail against a bowl is a property of the LETTERFORM, so what
/// the mark is held against is the face that drew it.
fn drawing_the_marks_tail(
    mark: &Mark,
    named: &[Candidate],
    best: &Candidate,
) -> Option<Candidate> {
    if !mark.carries_a_tail() {
        return None;
    }
    let cut_of = |candidate: &Candidate| -> Option<&'static Mark> {
        let face = candidate.face?;
        bank()[candidate.held]
            .faces
            .iter()
            .find(|cut| cut.face == face)
            .map(|cut| &cut.ink)
    };
    if cut_of(best).is_none_or(|cut| !cut.is_a_bare_bowl()) {
        return None;
    }
    named
        .iter()
        .copied()
        .filter(|candidate| {
            candidate.score >= MIN_MATCH
                && candidate.ch.is_ascii_alphanumeric()
                && cut_of(candidate).is_some_and(|cut| cut.carries_a_tail())
                // The character the mark was named AND A STROKE MORE: the ink this character's
                // own cut draws that the named one's does not, with no ink of the named one's
                // that this character's does not account for ([`carried_apart`]).
                && matches!(carried_apart(mark, candidate, best), Some((Some(_), None)))
        })
        .reduce(|held, found| if found.score > held.score { found } else { held })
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
/// closest face: the [`CLOSE_LOOK`] the narrowing keeps, and the closest FIGURE and the
/// closest LETTER besides.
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
/// EVERY character of the bank is weighed, in the order of the MOST its ink could agree with
/// the mark's ([`Mark::agreement_bound`]), and the walk stops where that bound falls to what
/// the poorest character held has already reached: a character whose ink cannot carry it past
/// the ones already held cannot be the answer, so leaving it out loses no reading, while
/// ranking the characters on a measure that is NOT the one the answer is scored by — their
/// proportions, which a page's own rendering moves — drops the character the page drew before
/// a single cell of its cut is compared.
///
/// Each step measures a character only while it can still change the step's answer: the
/// poorest character the shortlist holds is what the next one has to beat to enter it, and a
/// character that cannot reach [`NAMING_FLOOR`] enters no reading at all, so the agreement
/// kept for it is that floor rather than the exact figure.
fn candidates(mark: &Mark) -> Vec<Candidate> {
    let bank = bank();
    // The closest FIGURE and the closest LETTER by the PROPORTIONS: how wide and how tall a
    // mark stands is also exactly what separates a figure from the letter it was cut from, so
    // the pair the class comparison needs is the pair those four numbers rank.
    let mut figure = Ranking::<usize, 1>::new();
    let mut letter = Ranking::<usize, 1>::new();
    // The MOST each character of the bank could agree with this mark, over its own faces: the
    // order the characters are weighed in, and the bound the walk stops at.
    let mut bounded: Vec<(f32, usize)> = Vec::with_capacity(bank.len());
    for (index, candidate) in bank.iter().enumerate() {
        let apart = candidate
            .faces
            .iter()
            .map(|cut| mark.proportion_distance(&cut.ink))
            .fold(f32::MAX, f32::min);
        let bound = candidate
            .faces
            .iter()
            .map(|cut| mark.agreement_bound(&cut.ink))
            .fold(0.0f32, f32::max);
        bounded.push((bound, index));
        if candidate.ch.is_ascii_digit() {
            figure.offer(-apart, index);
        } else if candidate.ch.is_ascii_alphabetic() {
            letter.offer(-apart, index);
        }
    }
    let mut close = Ranking::<(usize, usize), CLOSE_LOOK>::new();
    bounded.sort_by(|held, found| found.0.total_cmp(&held.0));
    for (bound, index) in bounded {
        // Where the most this character could agree with the mark is no more than the poorest
        // character already held reached, neither it nor any character behind it in this order
        // can enter the reading, and the walk is over.
        if close
            .poorest()
            .is_some_and(|poorest| bound <= poorest + BOUND_SLACK)
        {
            break;
        }
        let mut scored = close.poorest().unwrap_or(0.0);
        // Which of the character's faces the mark's ink is closest to, as the grids stand:
        // the face the close look below measures FIRST, so that what every other face of
        // that character has to beat is already nearly the answer when it is measured.
        let mut closest = 0usize;
        for (at, cut) in bank[index].faces.iter().enumerate() {
            if mark.agreement_bound(&cut.ink) <= scored + BOUND_SLACK {
                continue;
            }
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
    /// Whether this mark's ink carries a MARK OF ITS OWN standing clear of the rest of it — the
    /// dot of an `i`, of a `j` — as the LETTER it was named is drawn with one: what says the
    /// page's rendering kept the marks its face draws clear of a stem
    /// ([`super::settle_dots`]).
    pub(super) drawn_apart: bool,
    /// Whether the reading rests on such a character where the ink itself is a BARE STEM, so the
    /// page would have had to draw a mark of its own and did not — as the character it was
    /// named, or as the letter the reading offers the word it stands in
    /// ([`drawn_in_marks_the_ink_does_not_carry`]).
    pub(super) named_apart: bool,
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

/// The FIGURE a face cuts from the same letterform as `letter` ([`CUT_FROM_ONE_LETTERFORM`]),
/// where `letter` is a letter it cuts one from at all.
///
/// What it is FOR: which CLASS a letterform belongs to is the one question a mark's own ink
/// cannot answer ([`Alike`]), so a mark standing in a word of FIGURES is read as the figure of
/// the letterform the ink named ([`super::settle_stems`]) — whichever side of a hair of
/// agreement the comparison that named it came down on.
pub(super) fn figure_cut_from(letter: char) -> Option<char> {
    CUT_FROM_ONE_LETTERFORM
        .iter()
        .find(|(_, cut)| *cut == letter)
        .map(|(figure, _)| *figure)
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

/// How many BANDS of its own height a mark's ROW WIDTHS are measured over ([`profile_of`]).
///
/// Sixteen, the side of the grid itself ([`FINE`]): a band is then a sixteenth of the mark's own
/// height, which at the sizes a page of small text is set at is about one pixel of the raster it
/// was drawn at, so the one stroke a face draws beside a stem falls in the same band of a mark
/// and of a template give or take the row either rounded it to — while the band a crossbar stands
/// in stays well clear of the band a serif, a bar or an arm stands in.
const PROFILE: usize = 16;

/// How much wider than a mark's own UPRIGHT one row of its ink must stand to carry a STROKE
/// BESIDE that upright, in capital heights ([`Profile::upright_rows`]).
///
/// What this has to stand clear of is the page's own rendering rather than another letterform: a
/// resampling spreads every stroke into a ramp a pixel or so either side of it and rounds the
/// terminals of a stem outwards by about as much, so a row a tenth of a capital wider than the
/// upright is that upright as the page drew it. Past that the ink is wider than any rendering of
/// a stem leaves it, and what stands there is a stroke of the letterform.
const SPUR: f32 = 0.12;

/// How much wider than a mark's own UPRIGHT one row of its ink must stand, as a share of that
/// UPRIGHT'S OWN WIDTH, to carry a stroke beside it CLEAR OF EITHER END of it
/// ([`Profile::inner_spur_bands`]).
///
/// A stroke beside a stem and the stem itself are two strokes of ONE face at one size, so what a
/// crossbar reaches past the stem it crosses is a share of that stem's own width — which is what
/// it stays whatever capital height the page was drawn at. A bar fixed against the CAPITAL HEIGHT
/// alone ([`SPUR`]) therefore asks a face's own crossbar to reach further past its stem the
/// heavier the face cut that stem, and at the raster a page's own text is set at it asks for more
/// than a crossbar reaches at all: a face sets the crossbar of its `t` about half a stem either
/// side of it, so a stem three pixels across carries a crossbar that reaches three pixels past
/// it, which at a capital height of two dozen pixels is a tenth of a capital and no more. The
/// narrower of the two bars is therefore what a row has to clear, and the ENDS of the ink — the
/// rows a rendering flares a terminal over — are left out of this measure to begin with, which is
/// what the fixed bar was standing in for there.
///
/// Half the upright, because that is the least a stroke of a face reaches past the stem it
/// crosses, while the ramp a resampling spreads either side of a stroke is a pixel of the page —
/// a quarter of a stem the page drew three pixels across, and less of a heavier one.
const SPUR_PAST_UPRIGHT: f32 = 0.5;

/// What share of a mark's own rows must be the UPRIGHT itself for its ink to be one upright
/// stroke ([`Mark::is_upright_stroke`]): the greater part of them.
///
/// A stem with one stroke beside it is a stem in every row but the few that stroke covers — a
/// crossbar, a bar, an arm or a hook is a pixel or two of the raster a page is set at, against a
/// stem standing the height of the letter. Ink drawn as a bowl, a spine or a diagonal stands
/// wider than its own median row over a good part of its height, and where its ink widens is its
/// letterform rather than a stroke beside a stem.
const MOSTLY_UPRIGHT: f32 = 0.7;

/// How many BANDS off a mark's own a character's stroke may stand and still be the SAME stroke
/// of the letterform ([`Profile::draws_the_strokes_of`]): two of the sixteen, an eighth of the
/// letter's height.
///
/// Two faces set their x-height, and a page's own rendering rounds a crossbar's rows, a fraction
/// of a letter apart, so the crossbar of a `t` stands within about that of where the face the
/// mark is held against lays it. Further than that and the ink stands where that character draws
/// nothing: the serif at the very top of a capital i, the bar of a `T`, the arm of an `L` at its
/// foot are each a stroke of their own letter and no crossbar.
const SPUR_REACH: usize = 2;

/// How many BANDS at each end of a mark's own height a stroke beside its upright may not reach if
/// it is to be a stroke of the letterform rather than the end of the stem itself
/// ([`Profile::inner_spur_bands`]): two of the sixteen, an eighth of the letter's height, which is
/// the row a resampling flares a terminal over, the row a rasteriser rounds a one-pixel stem out
/// in, and the serif, foot or flag a face sets at the end of a stem.
const SPUR_ENDS: usize = 2;

/// How close to the ninth decile of a line's mark heights a mark must stand to count as one
/// of the line's own CAPITALS when its height is measured ([`line_of`]): within a tenth,
/// which is the pixel or two a round letter overshoots a flat capital by at the sizes a page
/// is set at.
const NEAR_CAP: f32 = 0.9;

/// How many DIRECTIONS the ink around a mark's own counter is measured in ([`bowl_of`]):
/// twenty-four, one every fifteen degrees around that counter's centre.
///
/// Enough that the one stroke a face draws against a bowl — a tail a fifth of the bowl's own
/// girth across — falls in two or three of them and is measured against the directions it does
/// not reach, and few enough that each of them is measured over a ray of the ink rather than
/// over a single cell of it.
const BOWL_RAYS: usize = 24;

/// The step, in cells, the ink along one of those directions is measured at: a quarter of a cell,
/// so a ring a few cells thick is measured finely enough that the row a rasteriser rounds its edge
/// to is a fraction of the measurement rather than the whole of it.
const BOWL_STEP: f32 = 0.25;

/// How many DIRECTIONS away from a stroke standing against a bowl the bowl is taken as carrying
/// what that stroke stands over and above ([`bowl_of`]): three of the two dozen, a sixth of a turn.
///
/// A face cuts a tail about as thick as the ring it crosses, which from the middle of the counter
/// covers a direction or two either side of the one it stands in, so this is as near to the stroke
/// as the ring itself can be asked for. Further round than that is the bowl as the face draws it.
const BOWL_ARC: usize = 3;

/// How many cells a mark's shorter side must be measured over for the ink around its counter to
/// be measured at all ([`bowl_of`]): a dozen.
///
/// What the measure needs is a ring whose own girth is several cells: at a raster whose whole
/// letter is a handful of pixels a face draws the ring of an `O` one pixel thick and the tail of
/// a `Q` as that same pixel, so nothing about such ink says whether a stroke stands against its
/// bowl — exactly as nothing about it tells a notch from an opening ([`NOTCH_MEASURED`]). Ink
/// measured over fewer cells than this carries no such measure, and the reading of it stays the
/// grids' ([`Mark::is_a_bowl`]).
const BOWL_MEASURED: usize = 12;

/// How much further the ink of a bowl must reach across on one side of its counter's own centre
/// than on the side opposite it AND than the ring's own girth to carry a STROKE OF ITS OWN there,
/// as a share of that girth ([`Bowl::tail`]).
///
/// What this has to stand clear of is the page's own rendering rather than another letterform. A
/// bowl drawn ALONE — the ring of an `O`, of a `0`, of an `o` — is drawn alike on both sides of its
/// own centre whatever its stress: a face that draws its ring thin at the top and thick at the
/// sides draws it thin at the foot and thick at both sides, so the two directions opposite each
/// other carry the same girth, give or take the ramp a resampling spreads a stroke into and the
/// row a rasteriser rounds it to. Getting on for half, because a tail is a stroke of the same face
/// and the same size as the ring it stands against — a face sets one about as thick as the bowl it
/// crosses, and lays it where the ray across that bowl already passes through the ring — so where a
/// bowl carries one, the ink in that direction reaches getting on for twice as far across as the
/// ring alone, while two renderings of one ring differ by a fraction of one of its own strokes.
const TAIL: f32 = 0.45;

/// How many CELLS of the measurement the ink must reach further across in that direction for what
/// stands there to be a STROKE at all ([`Bowl::cells`]).
///
/// A share of the girth says that a stroke stands against the ring rather than that the face cuts
/// its ring unevenly ([`TAIL`]); what this says is that there is ink there to speak of. A page's
/// own rendering moves the edge of every stroke it draws by about a row of its raster — a bilevel
/// render drops the row of a modulated ring that fell under the floor telling ink from ground, a
/// resampling carries one past where the outline laid it — and at the rasters a page of small text
/// is set at, where a ring stands two or three cells thick, that row is a good share of the ring's
/// own girth. ONE CELL: more than that one row either way, and less than the stroke any face
/// draws, since a tail is cut about as thick as the ring it crosses.
const BOWL_EDGE: f32 = 1.0;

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
                FACES.len() + PIXEL_FACES.len() + OUTLINE_FACES.len() + SERIF_RASTERS.len() + 1,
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
