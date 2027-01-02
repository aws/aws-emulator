// SPDX-License-Identifier: CC0-1.0

//! Reading the text out of a RASTER document: the pixel side of
//! [`super::read_content`].
//!
//! Textract accepts a document "in PNG, JPEG, PDF, or TIFF format"; a raster in one of
//! those formats carries its text as ink rather than as characters, so it has to be
//! recognised. Nothing here is echoed from the request, keyed to a digest or
//! randomised: every line, word and character this module reports was measured off the
//! submitted pixels, and ink it cannot match to a glyph is reported as nothing at all.
//!
//! ## The pipeline
//!
//! 1. **Decode** — the `image` crate decodes the submitted bytes for the format its
//!    magic bytes name, bounded by [`MAX_RASTER_SIDE`], [`MAX_RASTER_PIXELS`] and
//!    [`MAX_RASTER_ALLOC`] so one request cannot turn a small compressed file into
//!    unbounded work.
//! 2. **Detect the page, then measure its ink** — WHERE the page sits on the raster is
//!    measured first ([`sheet`]): the sheet its marks stand on, which is the whole raster for
//!    a page rendered or scanned as a page and the part of it the sheet covers for a page
//!    photographed or scanned inside a larger frame. The page's ink is then measured INSIDE
//!    that page ([`Ink::within`]): Otsu's method (N. Otsu, 1979: the threshold that maximises
//!    the between-class variance of the grey histogram) splits it into ink and
//!    ground. Ink is the SMALLER of the two classes, so a light page with dark text and a
//!    dark page with light text are both read; two classes closer together than
//!    [`MIN_INK_CONTRAST`] are sensor or compression noise on a blank page, not ink. Each
//!    pixel then carries how far it lies from the ground's own level towards the ink's,
//!    rather than a bit: the text of a page rendered at any ordinary size is
//!    anti-aliased, and a stroke of a small glyph can be nothing but its own edges. The
//!    frame around a photographed sheet is no part of the page, so it takes no part in that
//!    split and carries no ink of its own: a page's marks are told from the ground THEY
//!    stand on, and counting the frame's pixels in would decide which of the page's tones is
//!    its ink by how much of the frame the sheet happens to cover.
//! 3. **Segment** — a horizontal projection profile of the ink gives the page's text
//!    lines; a vertical profile within one line gives its marks, and the way those marks
//!    are spaced — against the cell a monospaced line sets them in, or against the pitch a
//!    proportional one advances by — gives the word and column breaks ([`Separators`]).
//!    The page's RULES are struck out of its ink first ([`rules`]): a long thin straight run
//!    of ink running clear past the page's own characters is a ruling line, a border or an
//!    underline — page structure, which no face draws a character as — while a rule standing
//!    between two marks of a line is the boundary of the two CELLS they stand in.
//!    Where a line sets its FIGURES on one advance, as a proportional face does, two of them
//!    are separated by what their step covers past that advance rather than by the gap a
//!    narrow figure leaves inside its own cell ([`figure_advance`]).
//!    A run of inked columns is a candidate for ONE character, but at the size a page is
//!    drawn at it can hold two whose strokes touch, two whose boxes merely overlap — a
//!    proportional face sets letters whose ink reaches back under the letter before them
//!    ([`Ink::regions_in`]) — or be what is left of one whose thin stroke broke: which it
//!    is, is settled by NAMING ([`settle`]). Where such a run is divided, it is divided where its
//!    characters' facing sides MEET and never down the inside of one of them: a column crossing a
//!    COUNTER — ground a character's own strokes close around ([`Ink::counters_in`]) — runs
//!    through one character rather than between two, which is exactly where the ink of a word of
//!    round letters narrows most.
//! 4. **Recognise** — each mark is resampled into a frame anchored on the line it sits in
//!    and scored against every printable ASCII character of a bank of typefaces — the
//!    embedded 8x8 font, a pre-rasterised sans-serif face at several weights and sizes, the
//!    X11 fixed bitmap faces, and a proportional outline face rasterised at the sizes a page
//!    is set at — by how much of its ink and the character's is the same ink ([`glyphs`]).
//!    The best match above [`glyphs::MIN_MATCH`] is the character, and ink that is a filled
//!    AREA rather than strokes is matched to no character at all ([`glyphs::solid_of`]), since
//!    no face draws one that way;
//!    the mean winning score is the `Confidence` the blocks report, because it is the only
//!    confidence anything here actually measured — per word, per line and per page, each
//!    over the characters that block was read from.
//! 5. **Orient and separate** — steps 3 and 4 are run over the page as submitted AND over
//!    each of its quarter turns ([`Ink::turned`]), because a document can be scanned or
//!    photographed turned. The reading that accounts for most of the page's own ink
//!    ([`PageRead::strength`]) is the page's own, and the angle it was read at is what the
//!    `WORD` blocks report as `Geometry$RotationAngle`. A turn whose reading could not stand
//!    in place of the one taken as submitted — because that one already accounts for as much
//!    of the page's ink as any reading can ([`MOST_PAGE_INK_A_READING_NAMES`]) — is not read
//!    at all. Each turn that is read is read once more every
//!    way something that is NOT a character can be joining the marks of a line — a rule
//!    drawn across it, a panel of light text on a dark ground ([`Ink::variants`]) — and
//!    again the reading that accounts for most of the ink is the one reported. A reading that
//!    accounts for next to none of the frame's ink names the shapes of a PICTURE rather than
//!    the characters of a page, and that frame is reported as carrying no text at all
//!    ([`MIN_TEXT_READING`]).
//! 6. **Measure** — every line and every word also reports WHERE its ink was found, as
//!    the fraction of the SUBMITTED page it covers ([`MeasuredLine`], [`MeasuredWord`],
//!    mapped back out of the turn it was read at by [`Orientation`]), so the `Geometry`
//!    the blocks carry is the position and the size the recogniser measured rather than a
//!    typographic grid. Each measurement is both the box around the ink and its
//!    [`Outline`] — the four extreme marks themselves — so a block can report the
//!    fine-grained polygon around its item as well as the coarse box. The PAGE those
//!    fractions are of is the one detected in step 2.
//!
//! No maintained Rust crate performs offline OCR: the ones that exist either bind to a
//! C library or load neural-network weights from a file this emulator may not fetch, so
//! the recogniser itself is in-crate while the decoding (a format job) is the `image`
//! crate's, the typefaces it holds templates for are the font crates' (`font8x8`,
//! `noto-sans-mono-bitmap`, `embedded-graphics`, `ttf-noto-sans`) and the rasterising of the
//! outline face is `fontdue`'s.
//!
//! ## What it does not read
//!
//! One raster is ONE page. A multi-frame TIFF's later frames are not reported, because
//! the decoder hands this module a single image and a page nothing decoded is not a page
//! this service can describe; `DocumentMetadata.Pages` then says 1, which is what was
//! read. A PDF is not a raster and is not decoded here at all.
//!
//! ## Where it runs
//!
//! Every step here is bounded, but all of it is CPU-bound over a page whose size the
//! caller chose, so a request path reaches it through [`super::read_document`], which
//! runs it on tokio's BLOCKING pool: it occupies no async worker, and the
//! `spawn_blocking(..).await` that drives it is a real await point a timeout, a
//! cancellation or a shutdown can land on.
//!
//! One page is read several ways — at most a fixed four quarter turns, each read every way a
//! rule or a panel could be joining its marks, so at most a dozen readings — and each reading
//! is held to the same per-page ceilings ([`MAX_RASTER_PIXELS`], [`MAX_GLYPHS_PER_PAGE`]). The
//! work and the memory one request can cause therefore stay a fixed multiple of one page's,
//! which no request can choose.
//!
//! That bounded work is also done SIDE BY SIDE ([`named_together`]): naming a mark reads the
//! submitted pixels and the template bank and writes neither, so the lines of a page, the
//! marks of a line, the pieces a run is cut into and the pairs a join weighs are named on a
//! few threads of a pool this process keeps ([`naming_pool`]) rather than one after another.
//! What that is for is the
//! SYNCHRONOUS answer — a page of small text, whose letters' halos run together so that every
//! run of its ink is looked into for the characters it holds, costs thousands of those
//! comparisons, and a caller waiting on one request would otherwise wait for all of them in
//! turn. It costs nothing in fidelity: the answers are taken in the order the page sets them
//! and each of them is what a reading one mark at a time gives, since no mark's naming depends
//! on another's and the one thing the readings share — the request's naming budget
//! ([`Budget`]) — counts the same namings either way.

use std::io::Cursor;

use image::{GrayImage, ImageFormat, Limits};

use super::Unreadable;
use super::MAX_DOCUMENT_PAGES;

mod counters;
mod glyphs;
mod rules;
mod sheet;
mod spacing;

use rules::Rule;
use sheet::detected_page;

/// The largest side, in pixels, of a raster this service decodes. NOT an AWS limit: an
/// emulator-side bound so one request cannot allocate without end.
pub const MAX_RASTER_SIDE: u32 = 10_000;

/// The most pixels one raster page may hold. NOT an AWS limit: see [`MAX_RASTER_SIDE`].
/// The scan is linear in the pixel count, so this bounds the per-request CPU too.
pub const MAX_RASTER_PIXELS: u64 = 8_000_000;

/// The most bytes the decoder may allocate for one raster. NOT an AWS limit: it is what
/// stops a small compressed file from expanding into a large allocation.
pub const MAX_RASTER_ALLOC: u64 = 96 * 1024 * 1024;

/// The most glyph candidates one READING of a page may hold: the runs of inked columns its
/// lines fall into. NOT an AWS limit: it bounds the segmentation, which is linear in them.
/// A page of ordinary text holds a few thousand characters.
pub const MAX_GLYPHS_PER_PAGE: usize = 2_500;

/// The most marks one REQUEST may name, over every reading of its page. NOT an AWS limit:
/// naming one mark costs a comparison against every character of the recogniser's bank, so
/// this is what bounds the work a single request can cause.
///
/// It bounds the PRODUCT of the three factors that multiply, which no per-factor ceiling
/// does: how many marks a page's lines fall into ([`MAX_GLYPHS_PER_PAGE`]), how many pieces
/// of a run the segmentation names to settle where its characters end ([`cut_apart`],
/// [`join`]), and how many ways one page is read (four quarter turns, each read again for
/// what might be joining the marks of its lines). A page whose reading would cost more
/// naming than this is reported as too large rather than ground through: see [`Budget`].
///
/// It is set so that a page of ordinary text is read at every turn of it that could stand in
/// place of the reading taken as submitted ([`MOST_PAGE_INK_A_READING_NAMES`]) and still has
/// naming to spare — a page of [`MAX_GLYPHS_PER_PAGE`] marks read at four turns is 10,000 of
/// them, with the rest for the pieces the segmentation considers — while a page crafted to
/// make every run of ink look like several characters at every turn runs out.
pub const MAX_NAMINGS_PER_PAGE: usize = 30_000;

/// How much of a page's ink one reading of it must have accounted for ([`PageRead::
/// strength`]) for that reading to settle what is ON the page: there is then nothing left
/// for a reading that takes a rule or a panel out of it to find, so those readings are not
/// taken at all. NOT an AWS limit: it is what keeps the ordinary page — read as it stands —
/// from costing the readings an obscured one needs.
const SETTLED_READING: f32 = 0.3;

/// How much of a frame's own ink the reading of it must account for ([`PageRead::read_share`])
/// for that reading to be the TEXT THE FRAME CARRIES at all.
///
/// A frame carrying no text is not a frame carrying no INK: a picture's ink is the dark part
/// of what it shows — a head of hair, a garment, a shadow, the far side of a surface — and that
/// ink falls into marks of its own, along rows of its own, exactly as a page's characters do.
/// Some of those marks agree with some character of some face of the bank well enough to clear
/// the floor a reported character has to clear ([`glyphs::MIN_MATCH`]), because a bank of every
/// printable character in a few dozen faces holds a shape for nearly any ink; what such a frame
/// does NOT have is text, and reporting the handful of characters its shapes came nearest to
/// says a frame carries words that carries none.
///
/// What separates the two is how much of the frame's OWN INK the reading accounts for. The text
/// of a page IS that page's ink: nearly every mark on it is a character agreeing closely with
/// the letterform it was drawn as, so a reading of it stands near the ceiling one that named
/// every mark perfectly would reach ([`MOST_PAGE_INK_A_READING_NAMES`]) — and it stands there
/// however little of the sheet the text covers, since the share is taken over the ink and not
/// over the page. A picture's ink is the other way about: the few marks of it that were named
/// are a sliver of what it carries. So a reading accounting for less of the frame than this
/// names the shapes of a picture rather than the characters of a page, and the frame is
/// reported as carrying no text — the answer for an image that carries none. Where the line
/// sits: well clear of both. NOT an AWS limit; AWS states no such share, and what it is for is
/// to tell a reading of text from a reading of a picture.
const MIN_TEXT_READING: f32 = 0.3;

/// How far apart the two Otsu classes must be, in grey levels, for the darker one to be
/// ink. Below this the page holds one tone plus noise, which is a blank page.
const MIN_INK_CONTRAST: f32 = 24.0;

/// How much ink a pixel must carry to be part of a mark at all, as a fraction of the
/// ink a stroke of this page's own text carries: the segmentation reads the page's marks
/// through this floor, so an anti-aliased edge is part of the stroke it belongs to while
/// the halftone a lossy coding leaves around it is not.
const INK_FLOOR: f32 = 0.34;

/// How much better than the page as submitted a quarter turn must read for the page to be
/// reported as read at that turn, as a fraction of the recognition score. A turn that only
/// ties with the upright reading is a coincidence, not an orientation.
const MIN_ROTATION_GAIN: f32 = 0.05;

/// How much better than the page as submitted a QUARTER turn must read for the page to be
/// reported as read at that turn, as a fraction of what each accounted for.
///
/// More than a half turn needs ([`MIN_ROTATION_GAIN`]): a quarter turn reads across the
/// page's lines rather than along them, so it describes a different page — one line of text
/// becomes a column of slivers of several — and the marks it names are the blobs those
/// slivers make rather than the characters that were drawn. A page that really was scanned
/// at a quarter turn reads far better that way than upright, where its lines of text are
/// themselves the slivers.
const MIN_QUARTER_TURN_GAIN: f32 = 0.5;

/// How many characters a WORD must hold for the ink it was read from to count towards how
/// well the page was read ([`PageRead::strength`]): two, since what a word is, as against a
/// sliver of several lines read across them, is characters side by side.
const MIN_WORD_CHARACTERS: usize = 2;

/// The most of a page's own ink ONE READING of it can be credited with having named
/// ([`PageRead::strength`]).
///
/// A mark's ink counts for how far its match beat the floor every reported character has to
/// clear ([`glyphs::MIN_MATCH`]), and no match beats that floor by more than the whole of
/// the mark's ink, so a reading that named every mark of the page as closely as a template
/// can be named stands exactly here. It is a ceiling on the measure rather than a limit of
/// its own: the boxes two marks occupy may overlap — a letter whose ink reaches back under
/// the one before it — and the same ink is then credited to each of them, which no reading
/// of a page may be credited more than once for.
///
/// What it is FOR: a reading that already stands this high, by the margin another reading
/// would have to beat it by, cannot be bettered, so the readings that could not stand in its
/// place are not taken at all ([`read_raster`]).
const MOST_PAGE_INK_A_READING_NAMES: f32 = 1.0 - glyphs::MIN_MATCH;

/// How much of the page's ink a QUARTER or a HALF turn of it must itself have accounted for
/// ([`PageRead::strength`]) to be the turn the page is reported as read at.
///
/// A page whose marks are no characters at all — a drawing, a page in a face nothing here
/// matches — reads badly at every turn, and the turn that reads it least badly is a
/// coincidence, not a discovery: reporting it would turn such a page sideways and split its
/// one line of marks into a column of slivers. A page that really was scanned turned reads
/// WELL at its own turn, which is what this asks for.
const MIN_ALTERNATIVE_READING: f32 = 0.2;

/// How much better than the page as it stands a reading that takes a rule or a panel out of
/// it must read for that reading to be reported, as a fraction of what was accounted for.
///
/// A page that carries no rule and no panel reads much the same either way, and the
/// difference between the two readings is then the odd mark one of them happens to join or
/// separate: taking the one that is a hair better would report a page of marks that are no
/// characters as a panel of light text, split into as many lines as its counters make. A
/// page that really does carry a rule or a panel reads far better once it is out.
const MIN_VARIANT_GAIN: f32 = 0.1;

/// How much of the line's own character pitch a gap must cover to separate two WORDS on a
/// PROPORTIONAL line whose gaps show no boundary of their own: a space leaves a gap of a
/// good part of a pitch, while a gap inside a word is a letter's side bearing, a small part
/// of one.
const WORD_GAP_PITCH: f32 = 0.4;

/// The least of the line's own character pitch a gap must cover to be a space at all, which
/// is what keeps the boundary between two clusters of BEARINGS from being read as one
/// between bearings and spaces.
const MIN_SPACE_PITCH: f32 = 0.25;

/// How much of the line's own character pitch the step from its widest BEARING to its
/// narrowest SPACE must cover for the line's gaps to show where its words divide
/// ([`Separators::clustered_gap`]): a space's own advance is a quarter of an em where a
/// character's advance is half of one, so the step covers a good part of a pitch — while the
/// steps between the bearings of one word are the difference between two letters' side
/// bearings, which is a sliver of one.
const SPACE_CLEAR: f32 = 0.12;

/// How many passes a line's word gap is settled in ([`Separators::word_gap`]). NOT an AWS
/// limit: each pass takes in more of the line's gaps than the last, so a few of them is
/// where the boundary stops moving on any line a page sets.
const GAP_PASSES: usize = 4;

/// How much of the line's own character pitch the step from one FIGURE to the next must
/// cover PAST the advance the face sets its figures on for a space to stand between them.
///
/// A figure's own cell is the advance, so two figures of one number step by the advance
/// give or take where each inks inside it, while two figures with a space between them step
/// by the advance plus the space's own width — about a quarter of an em, where a figure's
/// advance is well over half of one. This sits between the two: above what inking a cell
/// differently moves a figure by, and below the narrowest space a face sets.
const FIGURE_SPACE_PITCH: f32 = 0.2;

/// How many of the line's own character pitches a gap must cover to separate two COLUMNS
/// rather than two words on a PROPORTIONAL line.
const COLUMN_GAP_PITCH: f32 = 2.0;

/// How many cells a step must cover to separate two WORDS on a MONOSPACED line: a letter
/// advances one cell and a space's step covers two, so the boundary sits between them.
/// Measured between the CELLS the two marks sit in ([`GlyphBox::cell_step_from`]), which is
/// what makes a whole number of cells a whole number of cells whatever each glyph inks
/// inside its own.
const LATTICE_WORD_CELLS: f32 = 1.5;

/// How many cells a step must cover to separate two COLUMNS rather than two words on a
/// MONOSPACED line.
const LATTICE_COLUMN_CELLS: f32 = 3.0;

/// How far from a whole number of cells, in cells, a monospaced line's marks may sit on
/// average. A cell holds a glyph's ink wherever the glyph puts it, so its centre wanders
/// inside the cell; a line whose marks wander further than this sits on no lattice, which
/// is what a line whose every letter advances by its own width does.
const MAX_LATTICE_DRIFT: f32 = 0.08;

/// Marks a line must carry for a lattice fit to say anything about it: a line of two marks
/// has one step, and one step fits any cell.
const MIN_LATTICE_MARKS: usize = 3;

/// How far either side of the line's own pitch a lattice cell is searched for, in
/// sixty-fourths of that pitch: the median step of a monospaced line is its cell, give or
/// take where two glyphs put their ink inside it, and a cell free to be anything else
/// would fit a proportional line by coincidence.
const LATTICE_SEARCH: i32 = 8;

/// Rows a run of inked rows must span to be a line of text rather than speckle.
const MIN_LINE_HEIGHT: usize = 2;

/// How much of a band's own width one row's single run of ink must span for that row to be
/// a RULE drawn across the line rather than part of a character.
const RULE_ROW_SHARE: f32 = 0.6;

/// How many times wider than it is tall a band must be to be read as a line of characters
/// with something drawn ACROSS it.
///
/// A rule runs across a line, and a panel holds one, so both are longer than the line is
/// tall, while no Latin character is twice as wide as its own line: a band narrower than
/// this holds one mark of the page's own ink, whose bar, crossbar or counters are no rule
/// and no text.
const MIN_RULE_BAND_ASPECT: f32 = 2.0;

/// The least a filled region may measure on a side, in pixels, to be read as a PANEL of
/// light text: a shorter or narrower one holds no character.
const MIN_PANEL_SIDE: usize = 8;

/// How much of a line's height a column's ink may cover for that column to be a HAIRLINE:
/// a sliver of ink no character's body leaves, which is what a bridge between two
/// characters looks like.
const MAX_HAIRLINE_SHARE: f32 = 0.08;

/// How much of its own box a band's ink must fill for the band to be a filled PANEL rather
/// than a line of characters: characters leave most of their line blank, and even the
/// heaviest single character leaves more of its own box blank than this.
const MIN_PANEL_FILL: f32 = 0.6;

/// Marks the ground inside a filled region must fall into for the region to be read as a
/// panel of light text rather than as one mark of its own: the counters and notches a
/// single heavy character leaves are fewer than this.
const MIN_PANEL_MARKS: usize = 3;

/// A run no taller than this that inks more than half the page's width is a rule or a
/// border, not a line of text.
const RULE_MAX_HEIGHT: usize = 3;

/// The most indent characters a line's left margin is reported as, so a page-wide
/// margin cannot stretch one line into a long string.
const MAX_INDENT: usize = 100;

/// How far short of what the marks of its own line match their characters at a run's own
/// name may fall before the segmentation looks inside it for the characters it holds.
///
/// Two letters whose ink runs together are a run no wider than one wide capital as often as
/// not — a narrow letter set against its neighbour — so width alone does not give them away.
/// What does is the NAME: the character such a run is named as is not the ink it carries,
/// and it matches a clear margin worse than the marks of the same line that are one
/// character each. Measured against the line's own marks rather than an absolute score, so
/// a page in a face nothing here is a copy of — where every mark matches middlingly — is
/// read as it stands instead of being looked into mark by mark.
const WEAK_MARK_MATCH: f32 = 0.1;

/// How far short of what the marks of its own line match their characters at a PIECE of a cut
/// run may be named and still be a character of that line ([`LookInside::floor`]).
///
/// Further short than a whole run of a character's ink may fall ([`WEAK_MARK_MATCH`]), because
/// a piece is named over the ink the cut LEFT it: the column a cut passes through carries the
/// halo of the neighbour's stroke as well as the end of the piece's own, and the stroke the
/// cut severed — the bar of a `T` reaching over the letter after it — is ink of the piece that
/// its own columns do not hold. So the same character is named less closely as a piece of a
/// run than it is standing alone on the same line.
const PIECE_MARK_MATCH: f32 = 0.15;

/// How wide one mark of a line may be, in that line's capital heights, before the
/// segmentation looks INSIDE it for the characters it holds: a run wider than this is wider
/// than the Latin characters a page's words are set with, so it may hold more than one of
/// them — which is a reason to look, not a verdict. What a run that IS one wide character
/// ([`one_character`]) is then read as is settled by the naming, as it is for a narrower run.
const MAX_MARK_WIDTH: f32 = 1.2;

/// How much wider than the widest glyph the recogniser holds a template for the ink of ONE
/// character may still measure: a fifth.
///
/// A mark's box is the ink past the floor that tells ink from ground, and a page's own
/// rendering leaves a halo around every stroke it draws — a page drawn small and ENLARGED most
/// of all, where every stroke is a ramp pixels wide. So the ink of one character measures
/// wider on the page than the template it was drawn from does, and ink is more than one
/// character only when it is wider than the widest glyph by more than that halo
/// ([`one_character`]).
const WIDEST_WITH_HALO: f32 = 1.2;

/// How wide the ink of ONE character of a line whose capitals stand `cap` pixels tall may
/// measure: the widest glyph the recogniser holds a template for ([`glyphs::widest_glyph`]),
/// and the halo the page's own rendering leaves around it ([`WIDEST_WITH_HALO`]).
///
/// What it is FOR: ink wider than this holds more than one character whatever single character
/// its joined ink is shaped like, so a division of it stands in place of the whole whatever
/// the two are named ([`cut_apart`]). A ceiling set BELOW the widest glyph would force that on
/// a `W`, an `M` or a percent sign standing on its own, and read the one character it is as
/// the two its halves are shaped like. Which runs are looked INTO at all is a lower bar
/// ([`MAX_MARK_WIDTH`]): looking costs a comparison, while this decides a reading.
fn one_character(cap: f32) -> f32 {
    glyphs::widest_glyph() * WIDEST_WITH_HALO * cap
}

/// How much wider than the cut it was named from the ink of ONE character may still measure,
/// in the capital heights of the line that drew it ([`wider_than_its_name`]).
///
/// It covers the halo a page's own rendering leaves either side of every stroke it draws — a
/// page drawn small and scaled up most of all, where a stroke reaches a ramp pixels wide into
/// the ground beside it — and the width one face's cut of a character stands apart from
/// another's. A good part of a stroke's own width, and no more: the ink of TWO characters set
/// tight measures half again what one of them does at the very narrowest.
const NAMED_WIDTH_HALO: f32 = 0.35;

/// How wide one mark of a line may be, as a multiple of the width of that line's OWN marks,
/// before the segmentation looks for a cut inside it.
///
/// A run has to be too wide BOTH ways to be cut: the capital height of a line is estimated
/// off the marks it carries, so a line of nothing but x-height letters sets it low and every
/// mark on such a line looks wide against it — while against the line's own marks none of
/// them does.
const MAX_MARK_PITCH: f32 = 1.6;

/// How wide ground a character's ink encloses must stand to be a COUNTER of that character, in
/// its line's capital heights ([`Ink::counters_in`]).
///
/// A face draws every counter it has — the ring of an `O`, the bowl of a `D`, the eye of an `e`
/// — a good part of the character's own width across, because a counter is what its strokes
/// close AROUND. What two characters set close leave between their facing sides is narrower than
/// that at its widest: a crescent the two sides pinch to nothing at the place they come nearest,
/// which is no counter of either of them.
const MIN_COUNTER_WIDTH: f32 = 0.12;

/// How much ink the stroke that closes a COUNTER carries, as the share of the way from a page's
/// own ground to its ink that the stroke's own body lies ([`Ink::counter_patches`]).
///
/// Well above the floor a mark is segmented through ([`INK_FLOOR`]) and below the body of a
/// stroke: a counter is ground a character's own strokes close AROUND, while two characters set
/// tight close the ground between their facing sides with the halo their rendering spread
/// between them, which is a hair of ink standing nowhere near a stroke's own weight.
const COUNTER_STROKE: f32 = 0.6;

/// The most places inside one run of ink the segmentation considers cutting it at. NOT an
/// AWS limit: naming one piece costs a comparison against the recogniser's bank, and the
/// pieces of a run are named over every sequence of these places, so this bounds the work
/// one run of ink can cause.
const MAX_CUT_CANDIDATES: usize = 20;

/// The most CONNECTED regions one run of ink may fall into for those regions to be read as
/// its marks ([`Ink::regions_in`]). NOT an AWS limit: naming one region costs a comparison
/// against the recogniser's bank. A run of a line's own characters falls into a handful of
/// them; one that falls into more is speckle or a dither pattern, which is read as the ink
/// it stands as.
const MAX_REGIONS: usize = 8;

/// The most pixels a run of ink may cover for its connected regions to be found at all. NOT
/// an AWS limit: finding them walks the run's own pixels, so this is what keeps the work and
/// the memory one run of ink can cause bounded whatever the page's size. A run holding two
/// characters of a line covers a few thousand pixels at the sizes a page is set at; a run
/// that covers a large part of the page is ink of another kind, which the cuts read as it
/// stands.
const MAX_REGION_PIXELS: usize = 1 << 18;

/// How narrow a piece of a cut run may be, in its line's capital heights: narrower than the
/// narrowest character a line sets, so two cuts that close together would separate a
/// character's own strokes rather than two characters.
const MIN_PIECE_WIDTH: f32 = 0.12;

/// How wide a mark may be, in its line's capital heights, to be a PIECE of a character
/// rather than a character: what is left of a letter whose thin stroke fell under the floor
/// that tells ink from ground.
const MAX_PIECE_WIDTH: f32 = 0.55;

/// How far apart, in its line's capital heights, two marks may be and still be pieces of
/// one character: the break a stroke leaves is a column or two, while the gap between two
/// letters is their own side bearings.
const MAX_PIECE_GAP: f32 = 0.14;

/// What a unit of ink that named no character is worth to the segmentation: a small cost, so
/// a cut or a join that leaves ink unaccounted for is taken only when what it does name is
/// worth more — and ink that is no character at all (a rule, a logo) is still left as it
/// stands rather than cut up until something matches it.
const UNNAMED_MARK: f32 = -0.08;

/// How tall a piece of a cut run must be, in its line's capital heights: as tall as a
/// character of that line, since what a cut separates is two of them.
const MIN_PIECE_HEIGHT: f32 = 0.45;

/// How much of what a run's own columns carry a column may carry and still be the
/// narrowing BETWEEN two characters.
///
/// Half again what they carry on average, because what a narrowing measures depends on the
/// letterforms either side of it: where two ROUND letters are set tight the ink narrows
/// where their arcs meet, and that narrowing still carries more ink than the COUNTER of
/// either of them does — so a ceiling at the average offers the counter of an `O` as the
/// place to cut and never the arc it stands between, which reads a round letter as the two
/// marks its halves are shaped like.
///
/// What keeps a letter whole is therefore not this ceiling but the NAMING: every narrowing
/// is offered and a cut is taken only where the pieces account for the run's ink better
/// than the whole of it did ([`cut_apart`]), so the inner strokes of an `M` or a `W` are
/// offered and refused rather than never offered at all.
const CUT_VALLEY: f32 = 2.0;

/// What cutting a run of ink at a column costs, per unit of STROKE the cut crosses there
/// over its line's own capital height: see the cut cost in [`cut_apart`]. A cut through the
/// halo between two characters crosses next to no stroke and costs next to nothing; one
/// through the middle of a character crosses all of it and costs a fair part of what naming
/// that character is worth.
///
/// A PART of it rather than the whole, because the column two characters really divide at is
/// not always a halo: a face sets its round letters so that the arc of the one runs into the
/// arc of the next, and a page rendered small and scaled up spreads every stroke into its
/// neighbour, so the narrowing where two such letters divide carries real stroke. Charging
/// that column what a character is worth leaves the pieces of such a run unable to pay for
/// the cut however well each of them is named, which reads two round letters as whatever one
/// mark their joined ink is shaped like.
///
/// Enough of it, though, that a cut THROUGH a stroke does not pay: the halves of a `W`, an
/// `M` or an `X` are each shaped like a letter of their own, so what separates a letter whose
/// middle the cut would cross from two letters whose halo it would cross is the ink in that
/// column and nothing else.
const CUT_COST: f32 = 0.15;

/// What that same cut costs inside a run that CANNOT be one character of its line: ink wider
/// than any character of the line can measure ([`one_character`]), or ink the recogniser names
/// a mark no word is set with, which is what several characters whose strokes ran together are
/// shaped like.
///
/// Less than half of it, because such a run is divided wherever its pieces name characters at
/// all ([`cut_apart`]): the reading that keeps it whole is no reading of one character of a
/// word, so what is left to settle is WHERE its characters divide — and the page where that
/// matters is the page whose letters are drawn touching, where the narrowest column of such a
/// run lies INSIDE one of its letters as often as between two of them (the leg of an `R`
/// against the arc of the letter after it). A cost that outweighs what the pieces name then
/// takes the cheap cut through a letter and credits the letter beside it with the ink it
/// severed.
///
/// Not nothing, though, for the reason the cost exists at all: a column that carries a whole
/// stroke is a character's own stroke severed, and a division that pays nothing for crossing
/// one divides such a run into every sliver its columns are shaped like.
const CUT_COST_DIVIDED: f32 = 0.07;

/// The least STROKE a cut is charged for crossing, as the share of its line's own capital
/// height a single stroke of the face the line is set in leaves in one column.
///
/// A face draws its strokes about an eighth of its capital height thick, and the floor that
/// tells ink from ground takes the anti-aliased edge off either side of one, so what a column
/// carries of a single stroke measures a fifth of that height or less at the rasters a
/// document's own text is set at — a fraction of what the body of a character carries, and no
/// more than the halo two characters set tight leave between them. Where a character's own
/// stroke really crosses the column ([`Ink::stroke_crosses_column`]) the cut severs that
/// stroke, and a severed stroke reports a character the page never drew, so it is charged for
/// one whether the column carries all of a stroke or the sliver a thin one leaves — but never
/// for more than as much again as the column really carries, since what this stands for is the
/// part of a stroke the floor took off and not a stroke the column has no ink of. What the
/// cost still tells apart is the column carrying the BODY of a character — several strokes, or
/// one standing the height of the line — from the column carrying one stroke, and both of
/// those from the halo, which carries no stroke at all and severs nothing.
const LEAST_STROKE_SEVERED: f32 = 0.2;

/// The marks a NUMBER is written with besides its figures: the point of a decimal fraction, the
/// comma of a thousands group, the solidus of a date, the hyphen of a range or a negative, the
/// colon of a time, the sign a money amount is set with and the per-cent sign.
///
/// A word set from nothing but figures, these marks and marks the ink left undecided is a
/// number, and every character of a number is a figure — which is what tells a nought from a
/// round capital inside an amount or a date ([`settle_stems`]).
const NUMBER_MARKS: &[char] = &['.', ',', '/', '-', ':', '$', '%'];

/// How many marks the ink named FIGURES outright a word must carry for the word itself — rather
/// than the two marks standing either side of one in doubt — to say that a mark cut from a
/// figure's own letterform is that figure ([`settle_stems`]).
///
/// Three, and a word carrying a mark a NUMBER is written with ([`NUMBER_MARKS`]) says it
/// whatever it carries beside it: an amount, a date, a time or a reference is set in three
/// figures or more, or punctuated as the number it is, while two figures around one letter are
/// as much a model, a grade or a part number as a number — so there the ink's own reading of
/// that letter stands.
const FIGURES_OF_A_NUMBER: usize = 3;

/// How much better the pieces of a cut run must account for its ink than the whole run
/// does, per unit of that ink, for the cut to be taken: the mean match of the pieces must
/// beat the whole's by this much.
///
/// A margin rather than a hair, because a run of ink can always be cut into pieces that
/// match SOMETHING a little better than the whole matched what it is: what the margin asks
/// for is the clear improvement that separating two letters really gives.
const CUT_GAIN: f32 = 0.01;

/// How far past the column a run is cut at, in its line's capital heights, a piece's own
/// strokes are followed for the ink they continue into ([`Ink::piece_in`]): about a quarter
/// of a character's width, which is as far as the bar of a `T`, the arm of an `L` or the
/// crossbar of a `t` reaches over the character beside it.
const OVERHANG_REACH: f32 = 0.25;

/// How thick a run of inked rows may be, in its line's capital heights, to be a STROKE that
/// reaches over the character beside it ([`Ink::piece_in`], [`Ink::column_carries_a_body`]): the
/// bar of a `T`, the arm of an `L` or the hook of a `J` is a stroke of a face at any weight,
/// while the stem, the bowl or the diagonal a column of a character's own BODY crosses is
/// thicker than this and reaches over nothing.
const OVERHANG_THICK: f32 = 0.3;

/// How much better than the whole run's own name a mark of PUNCTUATION a division of it
/// leaves must be named ([`LookInside::punctuation`]).
///
/// A letter whose own strokes a division would cut into the punctuation they are shaped like
/// — the two diagonals of an `X`, the arcs of an `S`, the bowl and tail of a `g` — is named
/// as that letter about as well as those pieces are named as their marks, while a figure set
/// tight against a mark the page really drew — a point inside an amount, a solidus inside a
/// date — leaves a mark whose ink agrees with it a clear margin better than the joined ink
/// agreed with any one character.
///
/// This margin is what keeps a letter whole, rather than any absolute score: how closely the
/// marks of a page are named at all is a property of that page — of the face it is set in, the
/// size it was drawn at and what its rendering left of every stroke — so a bar fixed above what
/// the marks of a line match their own characters at admits no mark of punctuation a page sets
/// inside a word, however exactly the ink is that mark, while the same bar on a page named more
/// closely throughout admits the halves of its letters. What a piece is held to is therefore
/// read off the line's own marks ([`WEAK_MARK_MATCH`], [`PIECE_MARK_MATCH`]), as every other
/// bar here is.
///
/// The SAME margin a division of a run that could be one character has to gain anywhere
/// ([`CUT_PIECE_GAIN`]), because it answers the one question: whether the pieces really are two
/// characters of the line rather than the halves of one. A wider margin asked of the piece that
/// is a mark of PUNCTUATION alone asks for an agreement no such mark reaches — a point, a comma
/// or a colon inks two cells of a frame scaled to the line's own capitals, so what it agrees
/// with its own character at stands below what a letter agrees with its own at, whatever the
/// page drew — and the punctuation a page really sets tight against a letter is then dropped
/// from the reading.
const PUNCTUATION_PIECE_GAIN: f32 = CUT_PIECE_GAIN;


/// How much better than the run's OWN name every piece of a cut must be named for a run no
/// wider than one character of its line to be cut at all.
///
/// Such a run is cut on the evidence that it holds two characters, and the evidence is that
/// each piece reads as a character of this line better than the whole read as one. A margin
/// rather than a hair: the halves of a letter whose face sets it with a thin waist — the bowl
/// and the tail of a `g`, the two arcs of an `s` — each match some mark of punctuation about
/// as well as the whole matches its own letter, and reading a letter as two of those is a
/// worse answer than leaving it whole.
const CUT_PIECE_GAIN: f32 = 0.08;

/// How much more closely the face a LINE is SET IN must draw a mark's ink as another letter or
/// figure than as the character the whole bank named it, for that other character to be the
/// reading ([`settle_faces`]).
///
/// Measured inside the ONE face, because that is where two characters can be weighed against
/// each other at all: a hair between two cuts of DIFFERENT faces says which of the bank's
/// faces is nearer the page, not which character the ink is. A margin rather than a hair, so
/// that a character the line's own face draws about as well either way is left as the ink
/// named it.
const ANOTHER_FACE: f32 = 0.04;

/// Marks a face of the bank must have named on one line for that face to be the face the line
/// is SET IN ([`settle_faces`]): a word's worth of them, since one or two marks agree with any
/// face by coincidence while a word's worth agree with the face they were really set in.
const MIN_FACE_MARKS: usize = 3;

/// A raster page's recognised text.
#[derive(Debug, Clone, PartialEq)]
pub struct Recognised {
    /// The page's text, one line per line of ink the recogniser read.
    pub text: String,
    /// The mean score of the characters recognised, as a percentage inside `Percent`'s
    /// `0..=100` range. Zero when the page carries no recognised text.
    pub confidence: f32,
    /// WHERE the recognised text sits on the page, one entry per line of `text` and in
    /// the same order, each with the words of that line in reading order.
    ///
    /// Every rectangle here was MEASURED off the submitted pixels — a word is the extent
    /// of the glyph run the line's text separates with a space or a tab, and a line the
    /// box enclosing its words — so the geometry the blocks report describes the document
    /// rather than a page template.
    pub lines: Vec<MeasuredLine>,
    /// The angle, in degrees, the page's characters were read at: `0.0` for a page read as
    /// it was submitted, and the quarter turn its characters are turned by when the page
    /// had to be turned to read them.
    pub rotation: f32,
    /// WHERE the PAGE was detected on the submitted raster: the extent of the sheet the
    /// page's marks stand on and the outline of that sheet's own corners, as fractions of
    /// that raster's own width and height ([`sheet::detected_page`]).
    ///
    /// What a `PAGE` block reports as its own `Geometry`. Measured off the pixels and never
    /// the extent of the page's INK, which is the extent of the blocks the page was read
    /// into.
    pub page: Marks,
}

/// Where something sits on a page, in the page-relative fractions `BoundingBox` and
/// `Point` are expressed in: `0.0` is the page's left or top edge and `1.0` its right or
/// bottom edge.
#[derive(Debug, Clone, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// The whole page: what was examined when there is no ink to bound.
    pub const fn whole_page() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            width: 1.0,
            height: 1.0,
        }
    }

    /// The rectangle enclosing every one of `rects`, or `None` when there are none.
    ///
    /// The one reading of "the box around these" over page-relative rectangles, so a block
    /// spanning several items — the words of a line, the glyphs of a word — is bounded the one
    /// way wherever those items were measured or stated.
    #[must_use]
    pub fn enclosing(rects: &[Self]) -> Option<Self> {
        let left = rects.iter().map(|rect| rect.left).fold(f32::MAX, f32::min);
        let top = rects.iter().map(|rect| rect.top).fold(f32::MAX, f32::min);
        let right = rects
            .iter()
            .map(|rect| rect.left + rect.width)
            .fold(f32::MIN, f32::max);
        let bottom = rects
            .iter()
            .map(|rect| rect.top + rect.height)
            .fold(f32::MIN, f32::max);
        (!rects.is_empty() && right >= left && bottom >= top).then_some(Self {
            left,
            top,
            width: right - left,
            height: bottom - top,
        })
    }
}

/// One point of a page, in the same page-relative fractions as [`Rect`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub x: f32,
    pub y: f32,
}

/// The OUTLINE of a set of marks: the four extreme marks of the set — the topmost, the
/// rightmost, the bottommost and the leftmost mark — as points on the submitted page.
///
/// Each of them is a mark that was really found, so the outline is inscribed in the box
/// around the same marks and touches each of its edges, and it follows the set's own skew
/// instead of restating the box's corners: a line of text whose last glyph sits lower
/// than its first outlines a slanted quadrilateral, while a solid rectangle of ink
/// outlines its own rectangle.
pub type Outline = [Vertex; 4];

/// Where a set of marks was found on the page: the box enclosing them and their outline.
///
/// `BoundingBox` is "an axis-aligned COARSE representation of the location of the
/// recognized item" and `Polygon` is, "within the bounding box, a FINE-GRAINED polygon
/// around the recognized item", so a block needs both, measured over the same marks.
#[derive(Debug, Clone, PartialEq)]
pub struct Marks {
    pub rect: Rect,
    pub outline: Outline,
}

impl Marks {
    /// The whole page, outlined by its own four corners: what was measured when there is
    /// nothing inside the page to bound it by.
    #[must_use]
    pub fn whole_page() -> Self {
        Self::of_rect(Rect::whole_page())
    }

    /// A rectangle that is the whole of what was measured, outlined by its own four corners,
    /// clockwise from its top-left one.
    ///
    /// For a measurement that established an extent and nothing finer: there is then no
    /// outline to report but the rectangle's own corners.
    #[must_use]
    pub fn of_rect(rect: Rect) -> Self {
        let (right, bottom) = (rect.left + rect.width, rect.top + rect.height);
        let vertex = |x: f32, y: f32| Vertex {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        };
        let outline = [
            vertex(rect.left, rect.top),
            vertex(right, rect.top),
            vertex(right, bottom),
            vertex(rect.left, bottom),
        ];
        Self { rect, outline }
    }
}

/// One word of a recognised line: where its ink sits, and the mean score its own
/// characters were recognised with.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasuredWord {
    pub marks: Marks,
    pub confidence: f32,
}

/// One recognised line: the mean score its characters were recognised with, and its
/// words — each with its own ink — in reading order. The line's own extent is the box
/// enclosing its words, which is where the block layer takes it from.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasuredLine {
    pub confidence: f32,
    pub words: Vec<MeasuredWord>,
}

/// A mean score as the percentage `Confidence` reports, inside `Percent`'s `0..=100`
/// range. Zero when nothing was recognised, because nothing was measured.
fn percentage(score_total: f32, score_count: usize) -> f32 {
    if score_count == 0 {
        0.0
    } else {
        (score_total / score_count as f32 * 100.0).clamp(0.0, 100.0)
    }
}

/// `Some(format)` when these bytes are a raster document format Textract reads.
///
/// The format comes from the bytes' own magic numbers, never from a declared name, and the
/// formats are the ones Amazon Textract names for a document of an operation — PNG, JPEG
/// and TIFF of the raster containers — whichever channel the document arrived on (see
/// [`super::DocumentChannel`]).
pub fn raster_format(bytes: &[u8]) -> Option<ImageFormat> {
    match image::guess_format(bytes) {
        Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Tiff)) => Some(format),
        _ => None,
    }
}

/// The name of the raster format these bytes DECLARE, whatever it is: `image`'s own
/// sniffing of the magic number at their head.
///
/// `None` says the bytes declare no raster format the sniffer knows — not that they are a
/// document. It is what lets [`super::read_content`] tell a document in a raster format
/// the service does not process from bytes that are not a raster at all.
pub fn declared_raster_format(bytes: &[u8]) -> Option<&'static str> {
    image::guess_format(bytes).ok().map(format_name)
}

/// How many PAGES the raster container `bytes` holds, as the container itself states: the
/// FRAMES of a TIFF, and the one page of every other raster format Amazon Textract reads.
///
/// A fact about the submitted document rather than about its pixels, so it is established
/// before a page is selected out of it: a TIFF is the one raster container that carries
/// several pages, each as a frame of its own (its image file directories, chained one to the
/// next), and a document of more pages than the operation reading it processes is refused for
/// the pages it holds (`super::Reads`, `super::pages_within`).
///
/// `None` where the container states no page structure at all — bytes whose directory chain
/// cannot be read — which says nothing about how many pages they hold; the decode that follows
/// then refuses them for what they are.
pub fn raster_pages(bytes: &[u8], format: ImageFormat) -> Option<usize> {
    if format != ImageFormat::Tiff {
        return Some(1);
    }
    // `tiff` is the decoder `image` itself reads a TIFF with; this walks the same directory
    // chain for its length, which is the frame count, and decodes no pixel of any frame.
    let mut decoder = ::tiff::decoder::Decoder::new(Cursor::new(bytes)).ok()?;
    let mut pages = 1usize;
    while decoder.more_images() {
        if pages >= MAX_DOCUMENT_PAGES.saturating_add(1) {
            // Past the most pages any path of this service reads, how many more the container
            // states changes no verdict, and walking them is work a caller chose the length of.
            break;
        }
        decoder.next_image().ok()?;
        pages += 1;
    }
    Some(pages)
}

/// Read the text of one raster document.
///
/// `Err` says why the document could not be read, with the variant the handlers answer
/// with the matching modelled error.
pub fn read_raster(bytes: &[u8], format: ImageFormat) -> Result<Recognised, Unreadable> {
    let name = format_name(format);
    // The header is read with the decoder's own size limits OFF, so a page over this
    // emulator's ceiling is refused as too large (what it is) rather than as unreadable.
    let (width, height) = reader(bytes, format, false)
        .into_dimensions()
        .map_err(|error| undecodable(name, &error))?;
    let pixels = u64::from(width) * u64::from(height);
    if width > MAX_RASTER_SIDE || height > MAX_RASTER_SIDE || pixels > MAX_RASTER_PIXELS {
        return Err(Unreadable::TooLarge(format!(
            "the document is {width}x{height} pixels; this emulator reads at most \
             {MAX_RASTER_SIDE} pixels on a side and {MAX_RASTER_PIXELS} pixels in all"
        )));
    }

    let decoded = reader(bytes, format, true)
        .decode()
        .map_err(|error| undecodable(name, &error))?;
    read_pixels(&decoded.into_luma8())
}

/// Recognise the text drawn on `gray` — the PIXELS of one page, however they were obtained.
///
/// The recognition stage of [`read_raster`], which decodes a raster document into them. A
/// reader that already HOLDS a page's pixels reaches it directly: the picture a PDF page
/// draws is a page of samples the document's own stream carries rather than a raster document
/// of its own (`super::pdf`), and it is recognised here exactly as a submitted raster is, so
/// one page of pixels answers one way whichever document carried it.
pub fn read_pixels(gray: &GrayImage) -> Result<Recognised, Unreadable> {
    // The ceilings again, on the frame that was actually decoded: the scan, the
    // segmentation and the ink mask are all sized from THIS image, so the budget must not
    // depend on the header having agreed with it.
    if gray.width() > MAX_RASTER_SIDE
        || gray.height() > MAX_RASTER_SIDE
        || u64::from(gray.width()) * u64::from(gray.height()) > MAX_RASTER_PIXELS
    {
        return Err(Unreadable::TooLarge(format!(
            "the document decodes to {}x{} pixels; this emulator reads at most \
             {MAX_RASTER_SIDE} pixels on a side and {MAX_RASTER_PIXELS} pixels in all",
            gray.width(),
            gray.height()
        )));
    }
    // WHERE the PAGE itself was detected on what was submitted, measured once off the
    // raster as it arrived: the sheet the page's marks stand on ([`sheet`]), which is the
    // whole raster for a page rendered or scanned as a page and the part of it the sheet
    // covers for a page inside a larger frame. It does not depend on the reading below,
    // because the page is the same page whichever turn its characters are read at.
    let page = detected_page(gray);
    // The page's characters are read INSIDE that page, against the page's own ground: the
    // frame a photographed sheet lies in is no part of the page, so it decides nothing about
    // what the page's ink is and nothing is read out of it ([`Ink::within`]).
    let ink = Ink::within(gray, page.pixels.as_ref());
    // What this request may spend on NAMING marks, over every reading of the page below:
    // one budget for the whole of it, so the readings cannot multiply the work (see
    // [`MAX_NAMINGS_PER_PAGE`]).
    let budget = Budget::new();
    // A document can be scanned or photographed turned, and a page's characters are only
    // recognisable at the angle they were drawn at, so the page is read as submitted AND at
    // each of its quarter turns. The reading of the page AS SUBMITTED stands unless a turn
    // of it reads the page clearly better BY THAT TURN's own margin ([`turn_gain`]), so a
    // page with little ink, or a page of marks that are no characters at all, is never
    // reported sideways on a coincidence — and the strongest of the turns that do stand in
    // its place is the one reported.
    let upright = read_every_way(&ink, Orientation::upright(&ink), &budget)?;
    let mut turned: Option<PageRead> = None;
    for turns in 1..4u8 {
        let gain = turn_gain(turns);
        // A turn is READ only where its reading could stand in place of the upright one. A
        // reading of this page accounts for at most [`MOST_PAGE_INK_A_READING_NAMES`] of its
        // ink, so once the upright reading stands that high by the margin this turn would
        // have to beat it by, no reading at this turn can be the page's own — and reading it
        // would cost the whole of a page's recognition to answer a question already settled.
        if upright.strength() * (1.0 + gain) >= MOST_PAGE_INK_A_READING_NAMES {
            continue;
        }
        let orientation = Orientation::turned(&ink, turns);
        let read = read_every_way(&ink.turned(turns), orientation, &budget)?;
        if !read.describes_better(&upright, gain) {
            continue;
        }
        if turned
            .as_ref()
            .is_none_or(|held| read.strength() > held.strength())
        {
            turned = Some(read);
        }
    }
    let best = turned.unwrap_or(upright);
    // And WHETHER what was read is the text of a frame at all: a reading that accounts for
    // next to none of the frame's own ink has named the shapes of a picture rather than the
    // characters of a page ([`MIN_TEXT_READING`]).
    let best = if best.read_share() >= MIN_TEXT_READING {
        best
    } else {
        PageRead::nothing()
    };

    Ok(Recognised {
        confidence: percentage(best.score_total, best.score_count),
        text: best.text,
        lines: best.lines,
        rotation: best.rotation,
        page: page.marks,
    })
}

/// How much better than the page as submitted a reading taken at `turns` quarter turns has
/// to read for the page to be reported as read at that turn.
///
/// A HALF turn of a page of text is still a page of lines of text, so the two readings are
/// comparable mark for mark and the better of them decides ([`MIN_ROTATION_GAIN`]). A
/// QUARTER turn reads ACROSS the page's lines instead of along them, which turns one line of
/// text into a column of slivers of several: a reading like that has to be clearly better,
/// not a little better, to be the page's own ([`MIN_QUARTER_TURN_GAIN`]).
fn turn_gain(turns: u8) -> f32 {
    if turns % 4 == 2 {
        MIN_ROTATION_GAIN
    } else {
        MIN_QUARTER_TURN_GAIN
    }
}

/// Read one turn of a page every way something that is NOT a character can be joining the
/// marks of its lines — a rule drawn across a line, a panel of light text on a dark ground
/// ([`Ink::variants`]) — and report the reading whose marks recognise best.
///
/// Every reading is of the same pixels, so a page that carries no such mark reads the same
/// either way: there is nothing in it to take out.
fn read_every_way(
    ink: &Ink,
    orientation: Orientation,
    budget: &Budget,
) -> Result<PageRead, Unreadable> {
    let mut best = recognise_page(ink, orientation, budget)?;
    // A page whose ink is already accounted for carries nothing to take out of it.
    if best.strength() >= SETTLED_READING {
        return Ok(best);
    }
    for variant in ink.variants() {
        let read = recognise_page(&variant, orientation, budget)?;
        // Clearly better, not a hair better: see [`MIN_VARIANT_GAIN`].
        if read.strength() > best.strength() * (1.0 + MIN_VARIANT_GAIN) {
            best = read;
        }
    }
    Ok(best)
}

/// What is left of the naming one request may do, over every reading of its page.
///
/// Every mark the recogniser names is charged here, wherever the naming happens: the marks
/// a line's runs of ink fall into, the pieces a run is cut into to settle where its
/// characters end, and the pairs a join considers. One budget serves the whole request, so
/// the factors that would otherwise multiply — marks per reading, pieces per run, readings
/// per page — are bounded by their PRODUCT, and a page that would cost more than
/// [`MAX_NAMINGS_PER_PAGE`] is reported as too large instead of being ground through.
///
/// A count rather than a clock: the same document then reads the same way on a fast machine
/// and a slow one, which a wall-clock deadline would not give.
///
/// The count is held in an ATOMIC, because the marks of one page are named on as many threads
/// as the host has ([`named_together`]): one budget still serves the whole request, and a page
/// is admitted or refused on exactly the namings it costs however they were shared out.
#[derive(Debug)]
struct Budget {
    left: ::std::sync::atomic::AtomicUsize,
}

impl Budget {
    fn new() -> Self {
        Self {
            left: ::std::sync::atomic::AtomicUsize::new(MAX_NAMINGS_PER_PAGE),
        }
    }

    /// Charge one naming, or say the page is too large to read.
    fn spend(&self) -> Result<(), Unreadable> {
        self.spend_all(1)
    }

    /// Charge `namings` of them at once — what a step that names a line's marks TOGETHER
    /// charges before it names any of them, so the page costs the same count whether its marks
    /// were named one after another or side by side.
    fn spend_all(&self, namings: usize) -> Result<(), Unreadable> {
        self.left
            .try_update(
                ::std::sync::atomic::Ordering::AcqRel,
                ::std::sync::atomic::Ordering::Acquire,
                |left| left.checked_sub(namings),
            )
            .map_err(|_left| {
                Unreadable::TooLarge(format!(
                    "reading the document's marks would take more than \
                     {MAX_NAMINGS_PER_PAGE} comparisons; this emulator makes at most that many \
                     for one page"
                ))
            })?;
        Ok(())
    }
}

/// Recognise `items` SIDE BY SIDE, one answer per item in the items' own order.
///
/// Naming a mark is a pure comparison against a bank of templates: it reads the submitted
/// pixels and the bank and writes nothing either of them, so the marks of a page can be named
/// on as many threads as the host has. What that buys is the SYNCHRONOUS answer — a page of
/// text costs thousands of those comparisons, and a client waiting on one request should not
/// wait for them one after another — and it costs nothing in fidelity: the answers are
/// collected in the order the items stand in and every one of them is the answer a reading
/// one at a time gives, since no item's reading depends on another's. The one shared thing is
/// the request's naming budget ([`Budget`]), which counts the same namings either way.
///
/// It spends no more of the host than the reading one at a time does, and it is no new place
/// for a request to grow the work it causes: the namings are the same namings, held to the
/// same per-request ceiling ([`MAX_NAMINGS_PER_PAGE`]) before any of them is made, and they
/// are spread over ONE bounded pool ([`naming_pool`]) that the whole process shares, however
/// many requests are being read at once — never over threads a request can ask for. The pool's
/// workers are not the async workers either: this runs on the blocking pool (see the module
/// docs), so a reading in flight still leaves the runtime free to answer a health check, a
/// timeout or a shutdown.
///
/// The first failure in item order is the one reported, which is the failure a reading one at
/// a time reaches first.
fn named_together<Item, Answer>(
    items: &[Item],
    name: impl Fn(&Item) -> Result<Answer, Unreadable> + Sync + Send,
) -> Result<Vec<Answer>, Unreadable>
where
    Item: Sync,
    Answer: Send,
{
    use ::rayon::iter::{IntoParallelRefIterator, ParallelIterator};

    // A single item costs a thread hand-off more than it costs to name, and most lines of a
    // page hold one run of ink to begin with.
    let Some(pool) = naming_pool().filter(|_| items.len() > 1) else {
        return items.iter().map(name).collect();
    };
    pool.install(|| {
        items
            .par_iter()
            .map(name)
            .collect::<Vec<Result<Answer, Unreadable>>>()
    })
    .into_iter()
    .collect()
}

/// The most threads this process names marks on, over every reading in flight.
///
/// NOT an AWS limit: it is what keeps the recognition from taking the host. The emulator shares
/// the machine with everything else the developer is running — their own test suite most of
/// all — so the naming is given a few threads rather than every core: a few is already most of
/// the answer, since what one reading of a page has to hand out is thousands of namings, while
/// a pool the width of the host would leave nothing else running during one read.
const MOST_NAMING_THREADS: usize = 8;

/// The pool the marks of a page are named on: ONE for the whole process, of at most
/// [`MOST_NAMING_THREADS`] workers, built when the first page is read.
///
/// `None` where the pool could not be built, which is this process having no threads to spare:
/// the naming then happens on the thread that asked for it, one mark after another, which is
/// slower and answers exactly the same.
fn naming_pool() -> Option<&'static ::rayon::ThreadPool> {
    static POOL: ::std::sync::OnceLock<Option<::rayon::ThreadPool>> =
        ::std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let threads = ::std::thread::available_parallelism()
            .map_or(1, ::std::num::NonZeroUsize::get)
            .min(MOST_NAMING_THREADS);
        ::rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .thread_name(|at| format!("textract-naming-{at}"))
            .build()
            .map_err(|error| {
                ::tracing::warn!(
                    error = %error,
                    "the marks of a page will be named one at a time: no pool could be built"
                );
            })
            .ok()
    })
    .as_ref()
}

/// One page read at ONE orientation: its text, what it was recognised with, and where its
/// words sit on the page as it was submitted.
struct PageRead {
    text: String,
    score_total: f32,
    score_count: usize,
    /// How much of the page's ink was named, and how well: see [`PageRead::strength`].
    named_ink: f32,
    /// The same over EVERY mark this reading named, a word of one character included: see
    /// [`PageRead::read_share`].
    read_ink: f32,
    /// How much ink the page carries for its text to be read out of, which that is measured
    /// against: the ink that is left once its RULES are struck, since a ruling line is
    /// structure rather than a mark any reading could name ([`rules`]).
    page_ink: f32,
    lines: Vec<MeasuredLine>,
    rotation: f32,
}

impl PageRead {
    /// The reading of a frame that carries NO TEXT: no line, no character and nothing
    /// recognised, which is what a frame whose ink is not the ink of characters reads as. Read
    /// as submitted, since there is no character on it to have been drawn turned.
    fn nothing() -> Self {
        Self {
            text: String::new(),
            score_total: 0.0,
            score_count: 0,
            named_ink: 0.0,
            read_ink: 0.0,
            page_ink: 0.0,
            lines: Vec::new(),
            rotation: 0.0,
        }
    }

    /// How much of the FRAME'S OWN INK this reading accounts for: the share of it the marks
    /// this reading named carry, weighted by how far each of their matches beat the floor a
    /// reported character has to clear ([`glyphs::MIN_MATCH`]).
    ///
    /// What tells a reading of TEXT from a reading of a PICTURE ([`MIN_TEXT_READING`]).
    ///
    /// Every mark the reading named counts, a word of ONE character included — which is what
    /// tells this measure from [`PageRead::strength`]. The two ask different questions: that
    /// one asks which of two readings of the SAME ink describes it better, where a reading
    /// falling into single marks standing apart is what reading a page across its own lines
    /// gives and has accounted for nothing; this one asks whether the ink is the ink of
    /// characters at all, and a page that really does set a word of one letter — an article, an
    /// initial, a figure — has its ink accounted for by that letter as by any other. Bounded
    /// like that measure, and for the same reason: two marks' boxes may overlap, and the ink
    /// they share is the page's once however many marks were read from it.
    fn read_share(&self) -> f32 {
        if self.page_ink <= 0.0 {
            return 0.0;
        }
        (self.read_ink / self.page_ink).clamp(0.0, MOST_PAGE_INK_A_READING_NAMES)
    }

    /// How well this reading of the page holds up as a whole, which is what one reading of
    /// a page is chosen over another by.
    ///
    /// The share of the page's OWN INK that was named, weighted by how far each mark's
    /// match beat the floor every reported character has to clear ([`glyphs::MIN_MATCH`]).
    /// Weighing the ink rather than counting the characters is what makes two readings of
    /// one page comparable: the same pixels carry the same ink whichever turn they are read
    /// at, so a page read at the turn its characters were drawn at — where nearly all of
    /// its ink is in marks that match their glyphs well — stands above the same page read
    /// sideways, where the slivers a turned line of text falls into match whatever they
    /// match barely at all, however many of them there are.
    ///
    /// Only the ink of a WORD of several characters counts ([`MIN_WORD_CHARACTERS`]):
    /// characters come in words, so a reading that falls into single marks standing apart —
    /// which is what a page read ACROSS its own lines falls into — has accounted for none of
    /// it, however well each of those marks happens to match something.
    ///
    /// No reading is credited with more than the share one that named every mark of the page
    /// perfectly would stand at ([`MOST_PAGE_INK_A_READING_NAMES`]): the boxes of two marks
    /// may overlap, where a letter's ink reaches back under the one before it, and the ink
    /// they share is the page's once however many marks were read from it.
    fn strength(&self) -> f32 {
        if self.page_ink <= 0.0 {
            return 0.0;
        }
        (self.named_ink / self.page_ink).clamp(0.0, MOST_PAGE_INK_A_READING_NAMES)
    }

    /// How well the characters this reading named agree with the ink they were named from:
    /// the mean score over them, or zero where it named none.
    ///
    /// What tells a page read at the turn it was DRAWN at from the same ink read at another
    /// turn: the marks of a page read along its own characters are the letterforms of the
    /// face it was set in and agree with them closely, while the same ink turned agrees
    /// middlingly with whatever its shapes happen to resemble, however much of the page
    /// those shapes cover.
    fn agreement(&self) -> f32 {
        if self.score_count == 0 {
            return 0.0;
        }
        self.score_total / self.score_count as f32
    }

    /// Whether this reading describes the page better than the reading `than` of the same
    /// ink, which it has to by the margin `gain` to be reported in its place.
    ///
    /// Both of what a reading is judged on, because the two say different things: the share
    /// of the page's ink the reading accounted for ([`Self::strength`]), and how well the
    /// characters it named agree with that ink ([`Self::agreement`]). A reading that covers
    /// more of the page while agreeing with it WORSE has not read the page at another turn —
    /// it has named turned ink after the characters it middlingly resembles — so it does not
    /// stand in place of the reading taken along the page's own characters.
    fn describes_better(&self, than: &Self, gain: f32) -> bool {
        self.strength() >= MIN_ALTERNATIVE_READING
            && self.strength() > than.strength() * (1.0 + gain)
            && self.agreement() >= than.agreement()
    }
}

/// Read the lines of ink of `ink`, which is the submitted page turned as `orientation`
/// says, measuring every word back in the frame of the page as it was submitted.
///
/// The page's RULES are read first and struck out of the ink its characters are read from:
/// a ruling line is page structure rather than text ([`rules`]), so it is never named as a
/// character, never joins the marks of the row it bounds into one, and never stands in the
/// frame, the pitch or the word separation the characters beside it are measured against —
/// while a rule standing between two marks of a line is what tells that row's cells apart.
fn recognise_page(
    ink: &Ink,
    orientation: Orientation,
    budget: &Budget,
) -> Result<PageRead, Unreadable> {
    let ruled = ink.rules();
    let struck = ink.without(&ruled);
    let ink = struck.as_ref().unwrap_or(ink);
    let lines = ink.text_lines()?;

    // The lines of a page are read SIDE BY SIDE: what each line is read as depends on that
    // line's own ink and on nothing any other line yields, so the one request's reading of a
    // page of many lines costs the lines' work spread over the host's threads rather than
    // their sum one after another. The answers are still taken in the page's own line order,
    // so the text, the scores and the measurements are exactly the ones a line-by-line
    // reading reports.
    let rendered: Vec<Option<RenderedLine>> = named_together(&lines, |line| {
        line.render(ink, &ruled, budget)
    })?;

    let mut text = String::new();
    let mut measured: Vec<MeasuredLine> = Vec::new();
    let mut score_total = 0.0f32;
    let mut score_count = 0usize;
    let mut named_ink = 0.0f32;
    let mut read_ink = 0.0f32;
    for rendered in rendered.into_iter().flatten() {
        text.push_str(&rendered.text);
        text.push('\n');
        score_total += rendered.score_total;
        score_count += rendered.score_count;
        named_ink += rendered.named_ink;
        read_ink += rendered.read_ink;
        measured.push(rendered.measured(ink, orientation));
    }

    Ok(PageRead {
        text,
        score_total,
        score_count,
        named_ink,
        read_ink,
        page_ink: ink.total_ink(),
        lines: measured,
        rotation: orientation.angle(),
    })
}

/// How a page was TURNED to read it, and the page's own size, which every measurement
/// taken at this orientation is expressed in.
///
/// A page read at a quarter turn is segmented and recognised in the turned frame, so every
/// rectangle it yields has to be mapped back out of that turn before it can describe the
/// document the caller submitted.
#[derive(Debug, Clone, Copy)]
struct Orientation {
    /// Clockwise quarter turns applied to the submitted page before it was segmented.
    turns: u8,
    /// The submitted page's width in pixels.
    width: usize,
    /// The submitted page's height in pixels.
    height: usize,
}

impl Orientation {
    /// Reading the page as it was submitted.
    fn upright(ink: &Ink) -> Self {
        Self::turned(ink, 0)
    }

    /// Reading the submitted page after `turns` clockwise quarter turns.
    fn turned(ink: &Ink, turns: u8) -> Self {
        Self {
            turns: turns % 4,
            width: ink.width,
            height: ink.height,
        }
    }

    /// The angle, in degrees, the characters read at this orientation are turned by ON the
    /// submitted page: turning the page clockwise to read it upright means its characters
    /// are themselves turned the other way.
    ///
    /// `Geometry$RotationAngle` is "a numerical value corresponding to the rotation of the
    /// WORD block. Possible values are 0, 90, 180, and 270", which is exactly the set of
    /// quarter turns a page is read at.
    fn angle(self) -> f32 {
        f32::from(u16::from((4 - self.turns) % 4)) * 90.0
    }

    /// Where the pixel `(x, y)` of the TURNED page sits on the submitted one.
    fn source(self, x: usize, y: usize) -> (usize, usize) {
        let last_x = self.width.saturating_sub(1);
        let last_y = self.height.saturating_sub(1);
        match self.turns {
            1 => (y, last_y.saturating_sub(x)),
            2 => (last_x.saturating_sub(x), last_y.saturating_sub(y)),
            3 => (last_x.saturating_sub(y), x),
            _ => (x, y),
        }
    }

    /// The rectangle `x0..=x1` by `y0..=y1` of the TURNED page, as a fraction of the page
    /// as it was submitted.
    fn rect(self, x0: usize, x1: usize, y0: usize, y1: usize) -> Rect {
        let (ax, ay) = self.source(x0, y0);
        let (bx, by) = self.source(x1, y1);
        let (left, right) = (ax.min(bx), ax.max(bx));
        let (top, bottom) = (ay.min(by), ay.max(by));
        let page_width = self.width.max(1) as f32;
        let page_height = self.height.max(1) as f32;
        Rect {
            left: (left as f32 / page_width).clamp(0.0, 1.0),
            top: (top as f32 / page_height).clamp(0.0, 1.0),
            width: ((right + 1 - left) as f32 / page_width).clamp(0.0, 1.0),
            height: ((bottom + 1 - top) as f32 / page_height).clamp(0.0, 1.0),
        }
    }

    /// Where the point `(u, v)` of the TURNED page — each a fraction of that page's own
    /// width and height — sits on the page as it was submitted.
    ///
    /// Turning the page back maps its corners onto the submitted page's: a quarter turn
    /// takes the turned page's top edge to one of the submitted page's sides, so a point
    /// measured while reading a turned page still names the pixel of the submitted page it
    /// was measured at.
    fn vertex(self, u: f32, v: f32) -> Vertex {
        let (x, y) = match self.turns {
            1 => (v, 1.0 - u),
            2 => (1.0 - u, 1.0 - v),
            3 => (1.0 - v, u),
            _ => (u, v),
        };
        Vertex {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
        }
    }
}

/// The refusal for a document in an accepted container whose bytes the decoder cannot
/// read (a truncated or otherwise undecodable file).
///
/// Such a document is one no page can be read out of, which is what
/// [`Unreadable::UnsupportedFormat`] says, and that refusal carries no reason of its own:
/// what the decoder tripped over is a detail of this emulator's reader, so it is logged
/// here instead of being answered to the caller.
fn undecodable(name: &str, error: &image::ImageError) -> Unreadable {
    ::tracing::debug!(
        format = name,
        error = %error,
        "the document's bytes could not be decoded"
    );
    Unreadable::UnsupportedFormat
}

fn format_name(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "PNG",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Tiff => "TIFF",
        // Reached through `declared_raster_format`, which names whatever format the
        // sniffer recognised so a refusal can be logged with it.
        other => other.extensions_str().first().copied().unwrap_or("raster"),
    }
}

/// A decoder for `bytes`, bounded so a small file cannot decode into a large one.
///
/// `bound_dimensions` turns the decoder's own width/height ceilings on, for the decode
/// itself; the header read leaves them off so this module can tell a page that is too
/// large from one that cannot be read at all.
fn reader(
    bytes: &[u8],
    format: ImageFormat,
    bound_dimensions: bool,
) -> image::ImageReader<Cursor<&[u8]>> {
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    // `Limits::no_limits()` rather than `default()`: the bounds below are this
    // emulator's, and starting from the crate's defaults would silently inherit them.
    let mut limits = Limits::no_limits();
    if bound_dimensions {
        limits.max_image_width = Some(MAX_RASTER_SIDE);
        limits.max_image_height = Some(MAX_RASTER_SIDE);
    }
    limits.max_alloc = Some(MAX_RASTER_ALLOC);
    reader.limits(limits);
    reader
}

// ---------------------------------------------------------------------------
// Binarisation
// ---------------------------------------------------------------------------

/// A page's ink: how much of it each pixel carries, from `0` for the page's own ground to
/// `255` for a pixel as dark as its text's own strokes.
///
/// The strength rather than a bit, because the text of a page rendered at a size at all
/// near the pixel grid is ANTI-ALIASED: the edge of every stroke is drawn part way between
/// the ink and the ground, and a stroke of a small glyph can be nothing but such edges. A
/// mark is segmented through [`INK_FLOOR`], so a stroke stays one mark, while the
/// recogniser measures the strengths themselves, so what it compares against a glyph is
/// the stroke's own weight.
struct Ink {
    width: usize,
    height: usize,
    ink: Vec<u8>,
}

/// The four EXTREME marks of a set of pixels — the topmost, the rightmost, the bottommost
/// and the leftmost — accumulated as the pixels are scanned.
///
/// One scan yields both what a block reports: the box around the marks is their bounds,
/// and the fine-grained outline of the block is the extremes themselves. Ties go to the
/// mark furthest along the page's own reading order, so one set of marks has one outline.
#[derive(Debug, Default)]
struct Extremes {
    top: Option<(usize, usize)>,
    right: Option<(usize, usize)>,
    bottom: Option<(usize, usize)>,
    left: Option<(usize, usize)>,
}

impl Extremes {
    /// Take the mark at `(x, y)` into the four extremes.
    fn mark(&mut self, x: usize, y: usize) {
        if self.top.is_none_or(|(tx, ty)| y < ty || (y == ty && x < tx)) {
            self.top = Some((x, y));
        }
        if self.right.is_none_or(|(rx, ry)| x > rx || (x == rx && y < ry)) {
            self.right = Some((x, y));
        }
        if self.bottom.is_none_or(|(bx, by)| y > by || (y == by && x > bx)) {
            self.bottom = Some((x, y));
        }
        if self.left.is_none_or(|(lx, ly)| x < lx || (x == lx && y > ly)) {
            self.left = Some((x, y));
        }
    }

    /// The pixel bounds `x0..=x1` by `y0..=y1` of every mark taken in, or `None` when none
    /// was: the leftmost and rightmost mark give the columns, the topmost and bottommost
    /// the rows.
    fn bounds(&self) -> Option<(usize, usize, usize, usize)> {
        Some((self.left?.0, self.right?.0, self.top?.1, self.bottom?.1))
    }
}

impl Ink {
    /// Measure how much ink each pixel of a grey page carries, for a page DETECTED on part
    /// of the raster it was submitted on: the pixels `page` covers are the page, and what
    /// lies outside them is the frame that page was photographed or scanned inside. `None`
    /// is a page that covers the whole of what was submitted.
    ///
    /// Otsu's method splits the page into its ink and its ground; the SMALLER class is the
    /// ink, so a light page with dark text and a dark page with light text are both read.
    /// Each pixel then carries the share of the way from the ground's own level to the
    /// ink's that it lies, which is `1` for a pixel as solid as the text's strokes and a
    /// fraction for the anti-aliased edge of one.
    ///
    /// Both steps are taken over the DETECTED PAGE alone. A page's marks are told from the
    /// ground THEY stand on, which is the page's own ground, and the frame around a
    /// photographed sheet is no part of the page: it stands on a tone of its own
    /// ([`sheet`]), so counting its pixels into the split would decide what the page's ink
    /// is by how much of the frame the sheet happens to cover — a page photographed inside a
    /// wide frame would have its own sheet read as the darker class and its characters as the
    /// ground they stand on. The frame itself carries no ink here for the same reason: it is
    /// no part of any page, so nothing is read out of it.
    fn within(gray: &image::GrayImage, page: Option<&sheet::Bounds>) -> Self {
        let width = gray.width() as usize;
        let height = gray.height() as usize;
        let of_page = |x: usize, y: usize| page.is_none_or(|bounds| bounds.holds(x, y));
        let level = |x: usize, y: usize| gray.get_pixel(x as u32, y as u32).0[0];
        let mut histogram = [0u64; 256];
        for y in 0..height {
            for x in 0..width {
                if of_page(x, y) {
                    histogram[level(x, y) as usize] += 1;
                }
            }
        }
        let total: u64 = histogram.iter().sum();
        let mut ink = vec![0u8; width * height];
        if let Some(split) = otsu(&histogram, total) {
            // One tone plus noise is no split at all: a blank page carries no ink, which is
            // what the zeroed measurement above already says.
            let dark: u64 = histogram[..=split.threshold as usize].iter().sum();
            let ink_is_dark = dark * 2 <= total;
            let (darker, lighter) = levels(&histogram, split.threshold);
            let (ground, ink_level) = if ink_is_dark {
                (lighter, darker)
            } else {
                (darker, lighter)
            };
            let reach = if (ink_level - ground).abs() >= 1.0 {
                ink_level - ground
            } else {
                1.0
            };
            for y in 0..height {
                for x in 0..width {
                    if !of_page(x, y) {
                        continue;
                    }
                    let value = f32::from(level(x, y));
                    let strength = ((value - ground) / reach).clamp(0.0, 1.0);
                    ink[y * width + x] = (strength * 255.0).round() as u8;
                }
            }
        }
        Self {
            width,
            height,
            ink,
        }
    }

    /// Whether `(x, y)` is part of a mark: see [`INK_FLOOR`].
    fn at(&self, x: usize, y: usize) -> bool {
        self.strength(x, y) >= INK_FLOOR
    }

    /// How much ink the pixel `(x, y)` carries, as a fraction of a solid stroke's.
    fn strength(&self, x: usize, y: usize) -> f32 {
        if x >= self.width || y >= self.height {
            return 0.0;
        }
        self.ink
            .get(y * self.width + x)
            .map_or(0.0, |ink| f32::from(*ink) / 255.0)
    }

    /// The same, for a point that may lie off the page altogether: what the recogniser
    /// measures a mark's frame through, since a frame reaches past the mark it is around.
    fn coverage(&self, x: isize, y: isize) -> f32 {
        if x < 0 || y < 0 {
            return 0.0;
        }
        self.strength(x as usize, y as usize)
    }

    /// This page turned `turns` quarter turns clockwise, so text drawn at that turn reads
    /// along the rows of the result.
    fn turned(&self, turns: u8) -> Self {
        let orientation = Orientation::turned(self, turns);
        let (width, height) = if orientation.turns % 2 == 1 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        let mut ink = vec![0u8; width * height];
        for y in 0..height {
            for x in 0..width {
                let (sx, sy) = orientation.source(x, y);
                ink[y * width + x] = self.raw(sx, sy);
            }
        }
        Self {
            width,
            height,
            ink,
        }
    }

    /// The ink of one pixel as it is stored, for a copy of this page that moves it.
    fn raw(&self, x: usize, y: usize) -> u8 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.ink.get(y * self.width + x).copied().unwrap_or(0)
    }

    /// Where the ink inside `x0..=x1` by `y0..=y1` sits on the submitted page: the box
    /// enclosing it, and the outline of the marks themselves.
    ///
    /// The outline's four points are the four EXTREME marks of that ink — the topmost, the
    /// rightmost, the bottommost and the leftmost mark found, each at the corner of its own
    /// pixel that faces away from the others. Every one of them is a mark that is really
    /// there, so the outline lies inside the box and touches each of its edges, and it
    /// follows the ink's own shape: the marks of a line whose glyphs do not all start at
    /// its top outline a slanted quadrilateral rather than the box's four corners.
    ///
    /// A rectangle with no ink in it at all cannot be outlined, so its own corners are
    /// reported: that is the whole of what was measured for it.
    fn marks(&self, x0: usize, x1: usize, y0: usize, y1: usize, orientation: Orientation) -> Marks {
        let right = x1.min(self.width.saturating_sub(1));
        let bottom = y1.min(self.height.saturating_sub(1));
        let mut extremes = Extremes::default();
        for y in y0..=bottom {
            for x in x0..=right {
                if self.at(x, y) {
                    extremes.mark(x, y);
                }
            }
        }
        Marks {
            rect: orientation.rect(x0, right, y0, bottom),
            outline: self.outline_of(&extremes, (x0, right, y0, bottom), orientation),
        }
    }

    /// The extreme marks of `extremes` as points on the submitted page, falling back to
    /// the corners of `x0..=x1` by `y0..=y1` for a rectangle no mark was found in.
    fn outline_of(
        &self,
        extremes: &Extremes,
        (x0, x1, y0, y1): (usize, usize, usize, usize),
        orientation: Orientation,
    ) -> Outline {
        let page_width = self.width.max(1) as f32;
        let page_height = self.height.max(1) as f32;
        // A pixel covers the cell `x..x+1` by `y..y+1` of the page, which is the same cell
        // `Orientation::rect` measures the box over, so a corner of the outline and the
        // edge of the box it touches are the same number.
        let corner = |(x, y): (usize, usize), rightwards: bool, downwards: bool| {
            orientation.vertex(
                (x + usize::from(rightwards)) as f32 / page_width,
                (y + usize::from(downwards)) as f32 / page_height,
            )
        };
        [
            corner(extremes.top.unwrap_or((x0, y0)), false, false),
            corner(extremes.right.unwrap_or((x1, y0)), true, false),
            corner(extremes.bottom.unwrap_or((x1, y1)), true, true),
            corner(extremes.left.unwrap_or((x0, y1)), false, true),
        ]
    }

    fn row_inked(&self, y: usize) -> bool {
        (0..self.width).any(|x| self.at(x, y))
    }

    /// The bands of inked rows of this page, top to bottom: one per line of marks.
    fn bands(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut y = 0usize;
        while y < self.height {
            if !self.row_inked(y) {
                y += 1;
                continue;
            }
            let top = y;
            while y < self.height && self.row_inked(y) {
                y += 1;
            }
            out.push((top, y - 1));
        }
        out
    }

    /// The leftmost and the rightmost inked column of the band `top..=bottom`.
    fn ink_columns(&self, top: usize, bottom: usize) -> Option<(usize, usize)> {
        let inked = |x: usize| (top..=bottom).any(|y| self.at(x, y));
        let left = (0..self.width).find(|x| inked(*x))?;
        let right = (left..self.width).rfind(|x| inked(*x))?;
        Some((left, right))
    }

    /// Which rows of the band `top..=bottom` carry a RULE: a single run of ink spanning
    /// most of the band's own width ([`RULE_ROW_SHARE`]).
    ///
    /// A rule drawn ACROSS a line — an underline, a cell border, a strike-through — joins
    /// every character it runs through into one mark, and a panel of light text on a dark
    /// ground is such a run in every one of its rows.
    fn rule_rows(&self, top: usize, bottom: usize, left: usize, right: usize) -> Vec<bool> {
        let span = RULE_ROW_SHARE * (right + 1 - left) as f32;
        (top..=bottom)
            .map(|y| {
                let mut longest = 0usize;
                let mut run = 0usize;
                for x in left..=right {
                    if self.at(x, y) {
                        run += 1;
                        longest = longest.max(run);
                    } else {
                        run = 0;
                    }
                }
                longest as f32 >= span
            })
            .collect()
    }

    /// The maximal runs of columns the mask `inked` marks within the rectangle
    /// `left..=right` by `top..=bottom`, left to right, each with its own extent.
    fn runs_in(
        &self,
        left: usize,
        right: usize,
        top: usize,
        bottom: usize,
        inked: impl Fn(usize, usize) -> bool,
    ) -> Vec<GlyphBox> {
        let column = |x: usize| (top..=bottom).any(|y| inked(x, y));
        let mut out = Vec::new();
        let mut x = left;
        while x <= right {
            if !column(x) {
                x += 1;
                continue;
            }
            let x0 = x;
            while x <= right && column(x) {
                x += 1;
            }
            let x1 = x - 1;
            let mut y0 = bottom;
            let mut y1 = top;
            for y in top..=bottom {
                if (x0..=x1).any(|cx| inked(cx, y)) {
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
            out.push(GlyphBox { x0, x1, y0, y1 });
        }
        out
    }

    /// This page read a second way, where something that is NOT a character joins the
    /// marks of a line into one: a rule drawn across the line, a hairline of ink spread
    /// between two characters, or a panel of light text on a dark ground.
    ///
    /// Each is a reading of the same pixels, not a guess about them: the caller reads the
    /// page every way and keeps the reading whose marks recognise best, so a page that
    /// carries none of them is unaffected by all.
    fn variants(&self) -> Vec<Self> {
        let mut out = Vec::new();
        out.extend(self.without_rules());
        out.extend(self.without_hairlines());
        out.extend(self.panels_read());
        out
    }

    /// This page with the HAIRLINES that bridge the marks of a line cleared, or `None` when
    /// it carries none.
    ///
    /// A column of a line carrying ink over only a sliver of the line's height
    /// ([`MAX_HAIRLINE_SHARE`]) is no part of a character's body: it is what ink spread
    /// between two characters leaves — the bridge a heavy stroke, a coarse threshold or a
    /// lossy coding puts between them — and it joins them into one mark. Whether such a
    /// column IS a bridge is established the way a rule is: by clearing it, and keeping the
    /// result only where what remains falls into more marks than before.
    ///
    /// A bridge stands BETWEEN two characters, so what makes a sliver one is a character's
    /// own stroke on both sides of it inside the same run of ink. A sliver at the edge of a
    /// run is part of the character it belongs to — the bar of a `T`, the crossbar of a `t`,
    /// the arm of an `L`, a serif — and clearing it would trim that character to the one its
    /// stem alone is shaped like rather than separate anything.
    fn without_hairlines(&self) -> Option<Self> {
        let mut cleared: Option<Vec<u8>> = None;
        for (top, bottom) in self.bands() {
            let Some((left, right)) = self.ink_columns(top, bottom) else {
                continue;
            };
            let band = bottom + 1 - top;
            let sliver = MAX_HAIRLINE_SHARE * band as f32;
            // Measured once per column of the band, not once per look: the segmentation
            // below reads the mask a column at a time, over a page whose size the caller
            // chose.
            let inked: Vec<bool> = (left..=right)
                .map(|x| (top..=bottom).any(|y| self.at(x, y)))
                .collect();
            let slivers: Vec<bool> = (left..=right)
                .map(|x| {
                    let ink = (top..=bottom).filter(|y| self.at(x, *y)).count();
                    ink > 0 && (ink as f32) <= sliver
                })
                .collect();
            let hairlines = bridges(&inked, &slivers);
            if !hairlines.iter().any(|bridge| *bridge) {
                continue;
            }
            let joined = self.runs_in(left, right, top, bottom, |x, y| self.at(x, y));
            let apart = self.runs_in(left, right, top, bottom, |x, y| {
                self.at(x, y) && !hairlines[x - left]
            });
            if apart.len() <= joined.len() {
                continue;
            }
            let cleared_ink = cleared.get_or_insert_with(|| self.ink.clone());
            for (offset, _) in hairlines.iter().enumerate().filter(|(_, bridge)| **bridge) {
                for y in top..=bottom {
                    cleared_ink[y * self.width + left + offset] = 0;
                }
            }
        }
        cleared.map(|ink| Self {
            width: self.width,
            height: self.height,
            ink,
        })
    }

    /// This page with the RULES drawn across its lines taken out, or `None` when it carries
    /// none.
    ///
    /// Whether a long run of ink is a rule BETWEEN characters is established by taking it
    /// out: if what remains falls into more marks than before, the run was joining
    /// characters; if it does not, the ink was part of one — the bar of a 'T', the crossbar
    /// of an 'H' — and it stays. A band too narrow to hold a line of characters
    /// ([`MIN_RULE_BAND_ASPECT`]) carries no rule at all, for the same reason.
    ///
    /// This is the case [`rules`] cannot measure, which is why both survive: a rule that is
    /// told from a character by its own SHAPE — far out of square, and running clear past the
    /// page's characters — is struck off the page before it is ever segmented, while the ink
    /// taken out here is a run too short or too heavy for its shape to say, whose being a
    /// rule is established only by what taking it out does to the marks of its own band. This
    /// is offered as one READING of the page beside the page as it stands ([`Self::variants`])
    /// rather than settled in advance, because that is all its evidence supports.
    fn without_rules(&self) -> Option<Self> {
        let mut cleaned: Option<Vec<u8>> = None;
        for (top, bottom) in self.bands() {
            let Some((left, right)) = self.ink_columns(top, bottom) else {
                continue;
            };
            let band = bottom + 1 - top;
            if ((right + 1 - left) as f32) < MIN_RULE_BAND_ASPECT * band as f32 {
                continue;
            }
            let rules = self.rule_rows(top, bottom, left, right);
            if !rules.iter().any(|rule| *rule) {
                continue;
            }
            let joined = self.runs_in(left, right, top, bottom, |x, y| self.at(x, y));
            let apart = self.runs_in(left, right, top, bottom, |x, y| {
                self.at(x, y) && !rules[y - top]
            });
            if apart.len() <= joined.len() {
                continue;
            }
            let cleaned_ink = cleaned.get_or_insert_with(|| self.ink.clone());
            for (offset, _) in rules.iter().enumerate().filter(|(_, rule)| **rule) {
                for x in left..=right {
                    cleaned_ink[(top + offset) * self.width + x] = 0;
                }
            }
        }
        cleaned.map(|ink| Self {
            width: self.width,
            height: self.height,
            ink,
        })
    }

    /// This page with its PANELS read as the light text they hold, or `None` when it
    /// carries none.
    ///
    /// A band whose ink FILLS most of its own box ([`MIN_PANEL_FILL`]) is not a line of
    /// characters: characters leave most of their line blank. It is a filled panel, and the
    /// characters of such a panel are the ground it leaves inside its own edge — light text
    /// on a dark ground is text all the same — so the panel is read by taking its ground for
    /// its ink, and only where that ground falls into marks of its own.
    fn panels_read(&self) -> Option<Self> {
        let mut read: Option<Vec<u8>> = None;
        for (top, bottom) in self.bands() {
            let Some((left, right)) = self.ink_columns(top, bottom) else {
                continue;
            };
            let (band, width) = (bottom + 1 - top, right + 1 - left);
            if band < MIN_PANEL_SIDE || width < MIN_PANEL_SIDE {
                continue;
            }
            // A panel holds a LINE of text, so it is wider than it is tall. A band that is
            // not is one mark of the page's own ink — a heavy character, a mark of a
            // drawing — whose ground is the shape of that mark rather than text.
            if (width as f32) < MIN_RULE_BAND_ASPECT * band as f32 {
                continue;
            }
            let inked = (top..=bottom)
                .map(|y| (left..=right).filter(|x| self.at(*x, y)).count())
                .sum::<usize>();
            if (inked as f32) < MIN_PANEL_FILL * (band * width) as f32 {
                continue;
            }
            let (inner_left, inner_right) = (left + 1, right - 1);
            let (inner_top, inner_bottom) = (top + 1, bottom - 1);
            let ground = self.runs_in(inner_left, inner_right, inner_top, inner_bottom, |x, y| {
                !self.at(x, y)
            });
            if ground.len() < MIN_PANEL_MARKS {
                continue;
            }
            // The panel's own ground, inked as strongly as the panel was: light text on a
            // dark ground is drawn with the contrast between the two, which is the contrast
            // the page was measured by.
            let read_ink = read.get_or_insert_with(|| self.ink.clone());
            for y in top..=bottom {
                for x in left..=right {
                    let inside = (inner_left..=inner_right).contains(&x)
                        && (inner_top..=inner_bottom).contains(&y);
                    read_ink[y * self.width + x] = if inside && !self.at(x, y) {
                        u8::MAX
                    } else {
                        0
                    };
                }
            }
        }
        read.map(|ink| Self {
            width: self.width,
            height: self.height,
            ink,
        })
    }

    /// The page's lines of text, top to bottom, with the glyph candidates of each.
    fn text_lines(&self) -> Result<Vec<InkLine>, Unreadable> {
        let mut lines = Vec::new();
        let mut glyph_budget = MAX_GLYPHS_PER_PAGE;
        for (top, bottom) in self.bands() {
            if bottom + 1 - top < MIN_LINE_HEIGHT {
                continue;
            }
            let glyphs = self.glyphs_between(top, bottom);
            if glyphs.is_empty() {
                continue;
            }
            // A short, page-wide run of ink is a rule or a border, not text.
            let inked_width = glyphs.last().map_or(0, |g| g.x1) + 1 - glyphs[0].x0;
            if bottom + 1 - top <= RULE_MAX_HEIGHT && inked_width * 2 > self.width {
                continue;
            }
            if glyphs.len() > glyph_budget {
                return Err(Unreadable::TooLarge(format!(
                    "the document holds more than {MAX_GLYPHS_PER_PAGE} marks to recognise; \
                     this emulator reads at most that many on one page"
                )));
            }
            glyph_budget -= glyphs.len();
            lines.push(InkLine {
                top,
                bottom,
                glyphs,
            });
        }
        Ok(lines)
    }

    /// How much ink this page carries in all: the ink of the pixels that are part of a MARK,
    /// which is the ink any reading of the page could name ([`INK_FLOOR`]).
    ///
    /// The floor is the one the segmentation reads the page's marks through, so what a
    /// reading is measured against is the ink it could have accounted for. A pixel under that
    /// floor belongs to no mark and is named by no reading, and a page whose GROUND lies a
    /// fraction of the way from its own level towards its ink — a sheet of its own tone
    /// standing on a frame of another, a photograph lit unevenly, a scan of tinted stock —
    /// carries that fraction over the whole of its area: counting it would measure every
    /// reading of such a page against ink no mark on it holds, and the shares a reading has
    /// to stand at to be the page's own ([`MIN_ALTERNATIVE_READING`], [`SETTLED_READING`])
    /// would then report the tone the page's marks stand on as a page nothing could read.
    ///
    /// The same pixels carry the same ink whichever turn they are read at, which is what
    /// lets [`PageRead::strength`] compare two readings of one page.
    fn total_ink(&self) -> f32 {
        self.ink
            .iter()
            .map(|ink| f32::from(*ink) / 255.0)
            .filter(|strength| *strength >= INK_FLOOR)
            .sum()
    }

    /// How much ink the rectangle of `glyph` carries.
    fn ink_in(&self, glyph: &GlyphBox) -> f32 {
        let right = glyph.x1.min(self.width.saturating_sub(1));
        let bottom = glyph.y1.min(self.height.saturating_sub(1));
        (glyph.y0..=bottom)
            .map(|y| (glyph.x0..=right).map(|x| self.strength(x, y)).sum::<f32>())
            .sum()
    }

    /// The glyph candidates of the band `top..=bottom`: the maximal runs of inked
    /// columns, left to right, each with its own ink extent.
    fn glyphs_between(&self, top: usize, bottom: usize) -> Vec<GlyphBox> {
        self.runs_in(0, self.width.saturating_sub(1), top, bottom, |x, y| {
            self.at(x, y)
        })
    }

    /// The mark the columns `x0..=x1` of `band` hold: the rectangle their ink occupies, or
    /// `None` when they carry none.
    fn mark_in(&self, x0: usize, x1: usize, band: &InkLine) -> Option<GlyphBox> {
        let right = x1.min(self.width.saturating_sub(1));
        let bottom = band.bottom.min(self.height.saturating_sub(1));
        let mut found: Option<GlyphBox> = None;
        for y in band.top..=bottom {
            for x in x0..=right {
                if !self.at(x, y) {
                    continue;
                }
                found = Some(match found {
                    None => GlyphBox {
                        x0: x,
                        x1: x,
                        y0: y,
                        y1: y,
                    },
                    Some(box_so_far) => GlyphBox {
                        x0: box_so_far.x0.min(x),
                        x1: box_so_far.x1.max(x),
                        y0: box_so_far.y0.min(y),
                        y1: box_so_far.y1.max(y),
                    },
                });
            }
        }
        found
    }

    /// How much STROKE one column of `band` carries: the ink past the floor that tells a
    /// page's ink from its ground, which is what a cut through that column crosses.
    fn stroke_in_column(&self, x: usize, band: &InkLine) -> f32 {
        let bottom = band.bottom.min(self.height.saturating_sub(1));
        (band.top..=bottom)
            .map(|y| ((self.strength(x, y) - INK_FLOOR) / (1.0 - INK_FLOOR)).clamp(0.0, 1.0))
            .sum()
    }

    /// Whether a character's own STROKE crosses one column of `band`, rather than the halo two
    /// characters' rendering left between them.
    ///
    /// A stroke carries its own body's ink ([`COUNTER_STROKE`]) somewhere down the column,
    /// however thin the face drew it and however much of its edge the floor that tells ink from
    /// ground took off; what bridges two characters set tight is a hair of ink standing nowhere
    /// near a stroke's own weight. This is the measure that tells the ground a character's
    /// strokes CLOSE AROUND from the pocket two of them leave between their facing sides
    /// ([`Ink::counter_patches`]), applied to one column instead of to a patch of ground.
    fn stroke_crosses_column(&self, x: usize, band: &InkLine) -> bool {
        let bottom = band.bottom.min(self.height.saturating_sub(1));
        (band.top..=bottom).any(|y| self.strength(x, y) >= COUNTER_STROKE)
    }

    /// Whether a column of `band` carries a character's own BODY: ink standing taller in that one
    /// column than any stroke a face reaches over the character beside it with
    /// ([`OVERHANG_THICK`]) — a stem, a bowl, a diagonal.
    ///
    /// What it separates is the two things a cut down a column can cross. A column of a
    /// character's BODY carries the character: dividing a run there divides one letter. A column
    /// carrying nothing but a stroke that reaches ACROSS it — the arch of an `n`, the arm of an
    /// `r`, the bar of a `T`, the crossbar of a `t` — carries only what that stroke's own
    /// rendering left of it there, which towards the end of such a stroke is a hair of ink.
    fn column_carries_a_body(&self, x: usize, band: &InkLine, cap: f32) -> bool {
        let bottom = band.bottom.min(self.height.saturating_sub(1));
        let (mut tallest, mut run) = (0usize, 0usize);
        for y in band.top..=bottom {
            if self.at(x, y) {
                run += 1;
                tallest = tallest.max(run);
            } else {
                run = 0;
            }
        }
        (tallest as f32) > OVERHANG_THICK * cap
    }

    /// Whether a character's own BODY stands on BOTH sides of the column `at` inside `run`: a
    /// column carrying one ([`Ink::column_carries_a_body`]) somewhere left of `at` and another
    /// somewhere right of it.
    ///
    /// What it settles is whether a stroke crossing `at` BRIDGES the ink either side of it. The
    /// arch of an `n`, an `m` or an `h` is one thin stroke carried from one stem of the letter to
    /// the next, and a stem stands on either side of it; a stroke that reaches OVER the mark the
    /// page set beside a letter — the arm of an `r`, the bar of a `T`, the crossbar of a `t` over
    /// a point, a comma or a colon — bridges nothing, because what stands on its far side is a
    /// mark of a cell or two and no body at all.
    fn a_body_stands_either_side(
        &self,
        at: usize,
        run: &GlyphBox,
        band: &InkLine,
        cap: f32,
    ) -> bool {
        (run.x0..at).any(|x| self.column_carries_a_body(x, band, cap))
            && (at + 1..=run.x1).any(|x| self.column_carries_a_body(x, band, cap))
    }

    /// The ink one PIECE of the run `within` is named from: the ink of its own columns
    /// `x0..=x1`, together with the ink of the STROKES that cross either end of it and belong
    /// to it, as far as `reach` columns of the rest of the run.
    ///
    /// A cut down a column separates two characters whose strokes touch, and a face sets
    /// characters whose strokes reach over their neighbour's columns — the bar of a `T`, the
    /// arm of an `L`, the hook of a `J` — so the column a cut is taken at leaves part of one
    /// character's own stroke standing in the other's columns. That stroke belongs to the
    /// character it is part of: a piece is therefore named over it as well, or the ink of a
    /// `T` whose bar was cut short is read as the character the rest of it is shaped like.
    ///
    /// What is followed is a STROKE and only a stroke: a run of inked rows no thicker than
    /// `follow`'s own measure, carried on column by column through the rows it reaches — its
    /// own rows and their immediate neighbours, since a stroke drawn at a slant moves a row
    /// per column — and dropped where the ink it reaches is no stroke but the BODY of a
    /// character, which reaches over nothing: a stem, a bowl or a diagonal standing at the cut
    /// is the piece's own ink up to the cut and no further, so the character beside it is not
    /// measured as part of it. `None` when the piece's own columns carry no ink at all.
    fn piece_in(
        &self,
        x0: usize,
        x1: usize,
        within: &GlyphBox,
        band: &InkLine,
        follow: Follow,
    ) -> Option<Region> {
        let right = x1.min(self.width.saturating_sub(1));
        let bottom = band.bottom.min(self.height.saturating_sub(1));
        if x0 > right || band.top > bottom {
            return None;
        }
        let mut pixels: Vec<(usize, usize)> = Vec::new();
        for y in band.top..=bottom {
            for x in x0..=right {
                if self.at(x, y) {
                    pixels.push((x, y));
                }
            }
        }
        if pixels.is_empty() {
            return None;
        }
        // Each end of the piece, and the way out of it: a stroke that stands in the column
        // beyond that end, against the piece's own ink there, is followed out as far as its
        // own ink runs on. It is the ink of the column BEYOND that has to be a stroke rather
        // than the piece's own, because the cut can fall anywhere across a character: the
        // crossbar of a `t` set tight against the letter after it runs on past the stem the
        // cut leaves standing at the piece's edge.
        for (edge, outward, limit) in [(x0, -1isize, within.x0), (right, 1isize, within.x1)] {
            let beyond = if outward < 0 {
                edge.checked_sub(1).filter(|next| *next >= limit)
            } else {
                (edge < limit && edge + 1 < self.width).then_some(edge + 1)
            };
            let Some(beyond) = beyond else {
                continue;
            };
            let own = self.row_runs(edge, band.top, bottom);
            for stroke in self.row_runs(beyond, band.top, bottom) {
                if stroke.1 + 1 - stroke.0 > follow.thick {
                    continue;
                }
                // Against the piece's own ink at its edge: a stroke that stands clear of it
                // is another character's, not the continuation of one of this piece's.
                if !own
                    .iter()
                    .any(|(above, below)| stroke.0 <= below + 1 && *above <= stroke.1 + 1)
                {
                    continue;
                }
                pixels.extend((stroke.0..=stroke.1).map(|y| (beyond, y)));
                pixels.extend(
                    self.along_stroke(
                        beyond,
                        stroke,
                        outward,
                        limit,
                        (band.top, bottom),
                        follow.one_column_in(),
                    )
                    .0,
                );
            }
        }
        Some(Region::of(&pixels))
    }

    /// The ink the stroke `rows` of column `from` runs on into, stepping `step` columns at a
    /// time: the pixels found and how many columns it was followed over.
    ///
    /// The walk stops at `limit`, after `follow`'s own reach of columns, where the next column
    /// carries no ink in the rows the stroke reaches, and where the ink it reaches there is
    /// thicker than a stroke — see [`Self::piece_in`].
    fn along_stroke(
        &self,
        from: usize,
        rows: (usize, usize),
        step: isize,
        limit: usize,
        (top, bottom): (usize, usize),
        follow: Follow,
    ) -> (Vec<(usize, usize)>, usize) {
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut held = rows;
        let mut at = from;
        let mut steps = 0usize;
        for _ in 0..follow.reach {
            let next = match step {
                step if step < 0 => match at.checked_sub(1) {
                    Some(next) if next >= limit => next,
                    _ => break,
                },
                _ if at < limit && at + 1 < self.width => at + 1,
                _ => break,
            };
            let Some(along) = self
                .row_runs(next, top, bottom)
                .into_iter()
                .filter(|(from, to)| to + 1 - from <= follow.thick)
                .find(|(from, to)| *from <= held.1 + 1 && held.0 <= to + 1)
            else {
                break;
            };
            found.extend((along.0..=along.1).map(|y| (next, y)));
            held = along;
            at = next;
            steps += 1;
        }
        (found, steps)
    }

    /// The contiguous runs of INKED ROWS column `x` carries inside `top..=bottom`, each as
    /// `(first, last)`: the strokes of the characters that column crosses.
    fn row_runs(&self, x: usize, top: usize, bottom: usize) -> Vec<(usize, usize)> {
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut from: Option<usize> = None;
        for y in top..=bottom {
            match (self.at(x, y), from) {
                (true, None) => from = Some(y),
                (false, Some(start)) => {
                    runs.push((start, y - 1));
                    from = None;
                }
                _ => {}
            }
        }
        if let Some(start) = from {
            runs.push((start, bottom));
        }
        runs
    }

    /// The CONNECTED regions of `run`'s ink inside `band`, in reading order: the marks its
    /// ink really falls into.
    ///
    /// A run of inked columns is the ink of one column range, which is not the same thing as
    /// the ink of one character: a proportional face sets letters whose ink reaches back
    /// under the letter before them — the hook of a `J`, the tail of a `Q` — so two
    /// characters' boxes overlap in columns while their strokes never touch, and no cut down
    /// a column separates them. What separates them is CONNECTION: a mark is the ink its own
    /// strokes reach, taken here over the eight neighbours of each inked pixel so that a
    /// stroke drawn at a diagonal stays one region.
    ///
    /// The regions are offered to the segmentation as one reading of the run beside the cuts
    /// ([`cut_apart`]); nothing is split unless the pieces are NAMED better than the whole.
    /// A run whose ink falls into more than [`MAX_REGIONS`] of them is left to the cuts: that
    /// is speckle or a dither pattern rather than a line's characters, and so is a run that
    /// covers more of the page than [`MAX_REGION_PIXELS`], which is more than the characters
    /// of one line of text ever do.
    fn regions_in(&self, run: &GlyphBox, band: &InkLine) -> Vec<Region> {
        let right = run.x1.min(self.width.saturating_sub(1));
        let bottom = band.bottom.min(self.height.saturating_sub(1));
        if run.x0 > right || band.top > bottom {
            return Vec::new();
        }
        let (columns, rows) = (right + 1 - run.x0, bottom + 1 - band.top);
        if columns.saturating_mul(rows) > MAX_REGION_PIXELS {
            return Vec::new();
        }
        let cell = |x: usize, y: usize| (y - band.top) * columns + (x - run.x0);
        let mut taken = vec![false; columns * rows];
        let mut found: Vec<Vec<(usize, usize)>> = Vec::new();
        let mut reached: Vec<(usize, usize)> = Vec::new();
        for y in band.top..=bottom {
            for x in run.x0..=right {
                if !self.at(x, y) || taken[cell(x, y)] {
                    continue;
                }
                taken[cell(x, y)] = true;
                reached.push((x, y));
                let mut region: Vec<(usize, usize)> = Vec::new();
                while let Some((at_x, at_y)) = reached.pop() {
                    region.push((at_x, at_y));
                    for (step_y, step_x) in [
                        (-1i32, -1i32),
                        (-1, 0),
                        (-1, 1),
                        (0, -1),
                        (0, 1),
                        (1, -1),
                        (1, 0),
                        (1, 1),
                    ] {
                        let next_x = at_x as i32 + step_x;
                        let next_y = at_y as i32 + step_y;
                        let inside = next_x >= run.x0 as i32
                            && next_x <= right as i32
                            && next_y >= band.top as i32
                            && next_y <= bottom as i32;
                        if !inside {
                            continue;
                        }
                        let (next_x, next_y) = (next_x as usize, next_y as usize);
                        if self.at(next_x, next_y) && !taken[cell(next_x, next_y)] {
                            taken[cell(next_x, next_y)] = true;
                            reached.push((next_x, next_y));
                        }
                    }
                }
                found.push(region);
                if found.len() > MAX_REGIONS {
                    return Vec::new();
                }
            }
        }
        let mut regions: Vec<Region> = found.iter().map(|pixels| Region::of(pixels)).collect();
        regions.sort_by_key(|region| (region.glyph.x0, region.glyph.y0));
        regions
    }

    /// How much ink `region`'s own pixels carry.
    fn ink_in_region(&self, region: &Region) -> f32 {
        (region.glyph.y0..=region.glyph.y1)
            .map(|y| {
                (region.glyph.x0..=region.glyph.x1)
                    .filter(|x| region.holds(*x as isize, y as isize))
                    .map(|x| self.strength(x, y))
                    .sum::<f32>()
            })
            .sum()
    }

    /// The columns INSIDE `run` where it might be cut: the places its ink narrows, which is
    /// what two characters whose strokes touch leave between them.
    ///
    /// A candidate is a column that carries no more ink than the columns either side of it
    /// — a valley of the run's own profile — and carries little enough of what the run's own
    /// columns carry ([`CUT_VALLEY`]) to be the narrowing between two characters rather than
    /// the thin middle of one, as the inner strokes of an M or a W are. The list is the
    /// deepest `most` of those (and never more than [`MAX_CUT_CANDIDATES`]), no two closer
    /// together than a character of this line could be narrow, in column order; a cut nearer
    /// an end of the run than that separates no character from the rest, so the ends are left
    /// out by the same measure ([`MIN_PIECE_WIDTH`]).
    ///
    /// No candidate crosses a COUNTER the run's own ink encloses ([`Ink::counters_in`]). A
    /// counter is ground a character's own strokes close around, so a column that crosses one
    /// runs down the inside of ONE character and divides that character rather than two: the
    /// deepest narrowings of a run of ROUND letters set tight are exactly their counters — the
    /// bowl of a `D`, the ring of an `O` — while the place two of them really divide is where
    /// their facing sides meet, which carries the most ink of any column between them.
    fn cut_candidates(
        &self,
        run: &GlyphBox,
        band: &InkLine,
        line: glyphs::Line,
        most: usize,
    ) -> Vec<usize> {
        // At least one column either side: what a cut separates is two characters, so the
        // narrowest piece there can be is a column, and the column before the first of them
        // is the one a valley is measured against.
        let margin = (MIN_PIECE_WIDTH * line.cap).ceil().max(1.0) as usize;
        let from = run.x0 + margin;
        let Some(to) = run.x1.checked_sub(margin) else {
            return Vec::new();
        };
        if from >= to {
            return Vec::new();
        }
        let bottom = band.bottom.min(self.height.saturating_sub(1));
        let profile = |x: usize| -> f32 { (band.top..=bottom).map(|y| self.strength(x, y)).sum() };
        let Some(typical) = median_of(&(run.x0..=run.x1).map(profile).collect::<Vec<f32>>()) else {
            return Vec::new();
        };
        let mut valleys: Vec<(f32, usize)> = (from..=to)
            .filter(|x| {
                let (left, here, right) = (profile(x - 1), profile(*x), profile(x + 1));
                // A real NARROWING: no more ink than either side of it and less than one of
                // them. A run whose profile is flat — a bar, a rule, a block of filled ink —
                // narrows nowhere, so it offers no cut at all rather than one at every
                // column of it.
                here <= left && here <= right && (here < left || here < right)
                    && here <= CUT_VALLEY * typical
            })
            .map(|x| (profile(x), x))
            .collect();
        // Deepest first, so the places the ink narrows most are the ones kept.
        valleys.sort_by(|one, other| {
            one.0
                .total_cmp(&other.0)
                .then_with(|| one.1.cmp(&other.1))
        });
        let counters = self.counters_in(run, band, line);
        let crosses_a_counter = |x: usize| {
            counters
                .get(x.saturating_sub(run.x0))
                .copied()
                .unwrap_or(false)
        };
        let apart = (MIN_PIECE_WIDTH * line.cap).max(1.0) as usize;
        let most = most.min(MAX_CUT_CANDIDATES);
        let mut kept: Vec<usize> = Vec::new();
        for (_, x) in valleys {
            if crosses_a_counter(x) {
                continue;
            }
            if kept.len() >= most {
                break;
            }
            if kept.iter().any(|held| held.abs_diff(x) < apart) {
                continue;
            }
            kept.push(x);
        }
        // Where the run is looked into for SEVERAL characters, the places it could be cut are
        // not only its narrowings: two ROUND letters set tight share the columns where their
        // arcs meet, and the run's profile then falls from the one letter to the other with no
        // valley between them at all — the only valleys such a run has are the counters of its
        // own letters. So the places left are filled with a sweep of the run, no two of them
        // closer than a character of this line could be narrow, and the naming settles which
        // of them hold its characters ([`cut_apart`]).
        for x in (from..=to).step_by(apart.max(1)) {
            if crosses_a_counter(x) {
                continue;
            }
            if kept.len() >= most {
                break;
            }
            if kept.iter().any(|held| held.abs_diff(x) < apart) {
                continue;
            }
            kept.push(x);
        }
        kept.sort_unstable();
        kept
    }
}

/// Which of a band's SLIVER columns bridge two characters: the ones with a character's own
/// stroke on both sides of them inside the same run of ink.
///
/// `inked` and `slivers` are index-aligned, one entry per column of the band:
/// `inked[column]` says the column carries ink at all, `slivers[column]` that all it carries
/// is a sliver ([`MAX_HAIRLINE_SHARE`]). One pass each way, so a band costs its own columns
/// rather than their square.
fn bridges(inked: &[bool], slivers: &[bool]) -> Vec<bool> {
    let mut before = vec![false; inked.len()];
    let mut stroke = false;
    for (column, inked) in inked.iter().enumerate() {
        if !inked {
            stroke = false;
            continue;
        }
        before[column] = stroke;
        if !slivers[column] {
            stroke = true;
        }
    }
    let mut after = vec![false; inked.len()];
    let mut stroke = false;
    for (column, inked) in inked.iter().enumerate().rev() {
        if !inked {
            stroke = false;
            continue;
        }
        after[column] = stroke;
        if !slivers[column] {
            stroke = true;
        }
    }
    (0..inked.len())
        .map(|column| slivers[column] && before[column] && after[column])
        .collect()
}

/// The threshold Otsu's method picks, and how far apart the classes it splits are.
struct Split {
    threshold: u8,
    separation: f32,
}

/// Otsu's threshold for a grey histogram, or `None` when the two classes it would split
/// are closer together than [`MIN_INK_CONTRAST`] — one tone plus noise, so no ink.
fn otsu(histogram: &[u64; 256], total: u64) -> Option<Split> {
    if total == 0 {
        return None;
    }
    let total = total as f64;
    let sum: f64 = histogram
        .iter()
        .enumerate()
        .map(|(value, count)| value as f64 * *count as f64)
        .sum();
    let mut below_weight = 0f64;
    let mut below_sum = 0f64;
    let mut best: Option<Split> = None;
    let mut best_variance = -1f64;
    for (value, count) in histogram.iter().enumerate().take(255) {
        below_weight += *count as f64;
        below_sum += value as f64 * *count as f64;
        let above_weight = total - below_weight;
        if below_weight == 0.0 || above_weight == 0.0 {
            continue;
        }
        let below_mean = below_sum / below_weight;
        let above_mean = (sum - below_sum) / above_weight;
        let delta = above_mean - below_mean;
        let variance = below_weight * above_weight * delta * delta;
        if variance > best_variance {
            best_variance = variance;
            best = Some(Split {
                threshold: u8::try_from(value).unwrap_or(u8::MAX),
                separation: delta as f32,
            });
        }
    }
    best.filter(|split| split.separation >= MIN_INK_CONTRAST)
}

/// The mean grey level of the two classes `threshold` splits a histogram into: the darker
/// class's and the lighter class's.
///
/// They are the levels the page's ground and its ink are really drawn at, which is what a
/// pixel's ink strength is measured between. A class with no pixels in it reports the
/// level it is bounded by, so a page of one tone measures no ink either way.
fn levels(histogram: &[u64; 256], threshold: u8) -> (f32, f32) {
    let mean = |range: std::ops::RangeInclusive<usize>, fallback: f32| {
        let mut weight = 0f64;
        let mut total = 0f64;
        for value in range {
            let count = histogram[value] as f64;
            weight += count;
            total += value as f64 * count;
        }
        if weight > 0.0 {
            (total / weight) as f32
        } else {
            fallback
        }
    };
    let split = threshold as usize;
    (
        mean(0..=split, f32::from(threshold)),
        mean(split + 1..=255, f32::from(threshold)),
    )
}

// ---------------------------------------------------------------------------
// Segmentation
// ---------------------------------------------------------------------------

/// One candidate mark: the rectangle its ink occupies.
#[derive(Debug, Clone, Copy)]
struct GlyphBox {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
}

impl GlyphBox {
    fn width(&self) -> usize {
        self.x1 + 1 - self.x0
    }

    fn height(&self) -> usize {
        self.y1 + 1 - self.y0
    }

    /// How far this mark's left edge stands past `before`'s: the STEP from one mark to the
    /// next, which is what a line that sets its characters on one advance separates them
    /// by.
    fn glyph_step_from(&self, before: &Self) -> f32 {
        self.x0.saturating_sub(before.x0) as f32
    }

    /// How far this mark's own CENTRE stands past `before`'s: the step from the cell one
    /// mark sits in to the cell the next sits in.
    ///
    /// What a MONOSPACED line separates its marks by, because a cell holds a glyph's ink
    /// wherever the glyph puts it: the step between two marks' left EDGES is a cell give or
    /// take the bearings the two glyphs leave inside their cells, which on a line that sets
    /// a narrow glyph beside a wide one is a good part of one.
    fn cell_step_from(&self, before: &Self) -> f32 {
        ((self.x0 + self.x1) as f32 - (before.x0 + before.x1) as f32) / 2.0
    }
}

/// A line of ink on the page.
struct InkLine {
    top: usize,
    bottom: usize,
    glyphs: Vec<GlyphBox>,
}

/// How far a STROKE that crosses a cut is followed, and what still counts as a stroke: the
/// measure [`Ink::piece_in`] reads a piece's ink by, in the pixels of the line it is on.
#[derive(Debug, Clone, Copy)]
struct Follow {
    /// How many columns past the cut the stroke is followed: see [`OVERHANG_REACH`].
    reach: usize,
    /// How many rows of ink one column of it may carry and still be a stroke rather than the
    /// body of a character: see [`OVERHANG_THICK`].
    thick: usize,
}

impl Follow {
    /// What a line of capital height `cap` follows a stroke by.
    fn of(cap: f32) -> Self {
        Self {
            reach: (OVERHANG_REACH * cap).round().max(0.0) as usize,
            thick: (OVERHANG_THICK * cap).round().max(1.0) as usize,
        }
    }

    /// The same measure one column further on: what is left of the reach once the column
    /// beyond the cut has been taken.
    fn one_column_in(self) -> Self {
        Self {
            reach: self.reach.saturating_sub(1),
            ..self
        }
    }
}

/// One CONNECTED region of a run's ink: the box it occupies, and which pixels of that box
/// its own strokes reach.
///
/// Two characters' boxes can overlap while their strokes never touch (see
/// [`Ink::regions_in`]), so a region carries the mask as well as the box: the ink of the
/// mark beside it stands inside the same rectangle and is not this mark's.
#[derive(Debug, Clone)]
struct Region {
    glyph: GlyphBox,
    /// Row-major over `glyph`'s own rectangle.
    own: Vec<bool>,
}

impl Region {
    /// The region `pixels` make up: the box around them, and the mask of which of that
    /// box's pixels they are.
    fn of(pixels: &[(usize, usize)]) -> Self {
        let mut extremes = Extremes::default();
        for (x, y) in pixels {
            extremes.mark(*x, *y);
        }
        // Every region comes from at least one pixel, so it has bounds; a region without
        // them is the empty box at the origin, which holds nothing.
        let (x0, x1, y0, y1) = extremes.bounds().unwrap_or((0, 0, 0, 0));
        let glyph = GlyphBox { x0, x1, y0, y1 };
        let mut own = vec![false; glyph.width() * glyph.height()];
        for (x, y) in pixels {
            own[(y - y0) * glyph.width() + (x - x0)] = true;
        }
        Self { glyph, own }
    }

    /// Whether `(x, y)` is one of this region's own pixels.
    fn holds(&self, x: isize, y: isize) -> bool {
        let inside = (self.glyph.x0 as isize..=self.glyph.x1 as isize).contains(&x)
            && (self.glyph.y0 as isize..=self.glyph.y1 as isize).contains(&y);
        inside
            && self.own[(y as usize - self.glyph.y0) * self.glyph.width()
                + (x as usize - self.glyph.x0)]
    }
}

/// One mark of a line as the segmentation settled it: its rectangle, the ink that rectangle
/// holds, and the character it was named with, if any.
#[derive(Debug, Clone, Copy)]
struct Settled {
    glyph: GlyphBox,
    ink: f32,
    named: Option<glyphs::Named>,
    /// Which run of ink this mark was CUT out of, where the cut settled that run's
    /// characters: the index of that run among the line's own.
    ///
    /// Such a cut was taken because every piece of it names a character of this line better
    /// than the whole run named one ([`LookInside`]), so the pieces are not weighed against
    /// each other again by [`join`]: putting them back together would be the same comparison
    /// answered the other way.
    piece: Option<usize>,
}

impl Settled {
    /// What this mark is worth to the segmentation: how far its match beat the floor every
    /// reported character has to clear, over the INK the mark was named from, and a small
    /// cost per unit of ink that named nothing.
    ///
    /// Weighed by the ink rather than counted per mark, because cutting a run of ink into
    /// pieces and joining pieces into one mark both leave the ink where it was: what the
    /// segmentation compares is therefore how well the same ink is accounted for either way,
    /// and it cannot win by naming more marks, each from less of it.
    fn value(&self) -> f32 {
        self.ink
            * self
                .named
                .map_or(UNNAMED_MARK, |found| found.score - glyphs::MIN_MATCH)
    }
}

/// Name every mark of `band`, cutting a run of ink whose strokes run together and joining
/// the pieces of a stroke that broke apart.
///
/// A run of inked columns is a candidate for ONE character, but at the size a page is
/// drawn at that candidate can be wrong every way: neighbouring letters set tight, or
/// spread by a heavy weight or a lossy coding, touch and come out as one run; a letter whose
/// ink reaches back under the one before it shares that one's columns without touching it at
/// all; and a thin stroke — the arch of an 'n', the waist of an 's' — can fall under the
/// floor that tells ink from ground and leave a letter in pieces. All three are settled by
/// NAMING: a cut or a split into the run's own connected regions is kept only where the
/// pieces are named better than the whole was, and a join only where the whole is named
/// better than its pieces, so a page that needs none of them is read exactly as its runs
/// stand.
///
/// Which runs are looked inside at all is settled by naming too: the ones too wide to be one
/// character of their line, and the ones whose own name falls a clear margin short of what
/// the line's other marks match at ([`WEAK_MARK_MATCH`]).
fn settle(
    ink: &Ink,
    band: &InkLine,
    line: glyphs::Line,
    budget: &Budget,
) -> Result<Vec<Settled>, Unreadable> {
    // How wide one mark of THIS line is: a run several times that holds more than one
    // character, whatever the line's capitals measure.
    //
    // Measured over the runs that CAN be one character — the ones no wider than the widest
    // glyph the recogniser holds a template for, over this line's own capitals
    // ([`glyphs::widest_glyph`]) — because a run of ink wider than that holds more than one
    // character and says nothing about how wide ONE of them stands. A line whose letters
    // mostly ran together with their neighbours would otherwise set this ceiling at the
    // width of a merged PAIR, and a run of three characters would then stand inside what one
    // character of the line may measure and never be looked into at all. Where no run of the
    // line is that narrow the line's own runs are all there is to measure, which is what they
    // then are.
    let single = (glyphs::widest_glyph() * line.cap).ceil() as usize;
    let widths = |keep: bool| {
        median(
            band.glyphs
                .iter()
                .map(GlyphBox::width)
                .filter(|width| !keep || *width <= single),
        )
    };
    let typical = widths(true).or_else(|| widths(false)).unwrap_or(1.0);
    let too_wide = (MAX_MARK_WIDTH * line.cap).max(MAX_MARK_PITCH * typical);
    // Every run named as it stands, which is what the pieces of a cut are weighed against.
    let whole: Vec<Settled> = named_together(&band.glyphs, |run| name(ink, *run, line, budget))?;
    // What the marks of THIS line match their characters at: the runs that fall a clear
    // margin short of it are the ones whose ink is not one character of the face the rest
    // of the line is set in.
    let matched = median_of(
        &whole
            .iter()
            .map(|mark| mark.named.map_or(0.0, |found| found.score))
            .collect::<Vec<f32>>(),
    )
    .unwrap_or(0.0);
    let mut cut: Vec<Settled> = Vec::new();
    for (index, (run, whole)) in band.glyphs.iter().zip(whole).enumerate() {
        // Which readings of this run are worth taking. A run TOO WIDE to be one character of
        // its line holds more than one, and where its characters' strokes touch only a cut
        // through the narrowing between them separates them: every place such a run narrows
        // is offered to the segmentation. A run whose own name falls SHORT of what the marks
        // of the same line match at may hold two characters that are no wider than one — two
        // narrow letters set tight read as the one letter their joined strokes are shaped
        // like — and there the single deepest narrowing of its ink is offered: that is where
        // two such characters divide, and offering one place rather than every place is what
        // keeps a middling mark of a page set in a face nothing here is a copy of from being
        // ground into the punctuation its pieces are shaped like. A run whose name is a clear
        // margin worse than its line's ([`WEAK_MARK_MATCH`]) is read by its own connected
        // regions too, since ink that is not joined is evidence of two marks.
        //
        // And so is a run that names NO CHARACTER OF A WORD however well it names it: the
        // words of a page are set with letters and figures, so a run of ink whose own name is
        // a brace, a solidus or a percent sign is no reading of one character of a word, and
        // two letters whose strokes ran together are shaped like exactly such a mark as often
        // as not. Its pieces are then held to what the line's own marks match at
        // ([`WEAK_MARK_MATCH`]) rather than to the run's own score, since that score is the
        // agreement of a character the line's words are not set with.
        let character = names_a_character_of_a_word(&whole);
        let short = !character || whole.named.is_none_or(|found| found.score < matched);
        let weak = whole
            .named
            .is_none_or(|found| found.score < matched - WEAK_MARK_MATCH);
        let wide = (run.width() as f32) > too_wide || wider_than_its_name(run, &whole, line);
        let look = LookInside {
            cuts: if wide {
                MAX_CUT_CANDIDATES
            } else {
                usize::from(short || cuttable(&whole))
            },
            // A cut taken on a run that is NOT too wide is taken on the evidence that both
            // of its pieces are characters of this line, so each of them has to be named as
            // well as a piece of this line's own marks is ([`PIECE_MARK_MATCH`]) AND at least as well as
            // the whole run was: without that, the one narrowing of a letter the face sets
            // with a thin waist — a `g`, an `s` — would be read as the two marks of
            // punctuation its halves are shaped like.
            //
            // At least as well, and no more than that, because the ink of two letters set
            // tight is named as the one character it is shaped like about as closely as a
            // single mark of the same line is named as its own: what then says the run holds
            // two characters is that EVERY piece of it is a character of the line in its own
            // right and that the pieces account for the run's ink better than the whole did
            // ([`CUT_GAIN`]), which is weighed over that ink rather than per piece.
            //
            // A run TOO WIDE to be one character holds more than one whatever its pieces are
            // named, so the cut is taken on the width rather than on the whole run's own name —
            // but its pieces are still the CHARACTERS OF THIS LINE, each named as closely as a
            // piece of one of its own marks is. The width says the run holds more than one
            // character; it says nothing about which slicing of it names them, and admitting a
            // piece at any agreement at all lets the division that accounts for the run's ink
            // best insert a sliver, named as no mark of the line is named, between the two
            // characters the page really drew there.
            floor: if character && !wide {
                (matched - PIECE_MARK_MATCH).max(whole.named.map_or(0.0, |found| found.score))
            } else {
                matched - PIECE_MARK_MATCH
            },
            // What a cut separates is two characters of a WORD, and a word is set with
            // letters and figures: a run the recogniser names as one of those is a letter
            // of the line's text, and a letter does not divide into the marks of
            // PUNCTUATION its own strokes are shaped like — the two diagonals of an `X`,
            // the arcs of an `S`, the bowl and tail of a `g` — unless the ink of such a mark
            // really is one, which is what a name a clear margin better than the whole run's
            // own says ([`PUNCTUATION_PIECE_GAIN`]): a figure set tight against a point or a
            // solidus the page drew leaves exactly that, while a letter is named as well as
            // its own character as any piece of it is named as the mark it is shaped like.
            // Beside that margin, such a piece is still held to being a mark of this line —
            // named as closely as a piece of one of its own marks is ([`PIECE_MARK_MATCH`]) —
            // rather than to any fixed score, for the reason every other bar here is read off
            // the line's marks. A run that names punctuation itself, or names nothing at all —
            // which is what several characters whose strokes ran together name — carries no
            // character for its pieces to be weighed against, and its pieces are then held to
            // naming a mark of this line as closely as its own single marks name theirs: the
            // halves of a round letter are a pair of brackets and the slice a cut takes off a
            // stroke is a bar, and neither is the mark the page drew there.
            punctuation: if character {
                (whole.named.map_or(0.0, |found| found.score) + PUNCTUATION_PIECE_GAIN)
                    .max(matched - PIECE_MARK_MATCH)
            } else {
                matched
            },


            settles: (!wide).then_some(index),
            character,
            regions: wide || weak,
        };
        cut_apart(ink, band, whole, line, look, budget, &mut cut)?;
    }
    join(ink, band, cut, line, budget)
}

/// Whether a cut of this run could be taken at all, so that the single deepest narrowing of
/// its ink is worth offering to the segmentation.
///
/// Two letters set tight are shaped like some third character as often as not — and the third
/// character can be a WIDE one, which no width tells from the pair, and the pair can be named
/// as closely as the line's own single marks are, which no score tells from them either. So
/// the narrowing is offered wherever the pieces could still win it: every piece of such a cut
/// has to be named a clear margin better than the whole run was ([`CUT_PIECE_GAIN`]), which a
/// run already named as closely as a template can be named leaves no room for, and for those
/// the naming the pieces would cost cannot change the reading.
fn cuttable(whole: &Settled) -> bool {
    whole
        .named
        .is_none_or(|found| found.score + CUT_PIECE_GAIN <= 1.0)
}

/// Whether a run of ink is WIDER than the character it was named as is drawn.
///
/// A face sets each of its characters in the width of that character's own ink, so ink much
/// wider than the cut it was named from is not one drawing of that character however closely
/// the two agree over a frame that holds either: it is the ink of more than one character,
/// which two letters set tight leave — and a pair like that is shaped like some third
/// character as often as not, so neither the run's width against its line's own marks nor the
/// closeness of its name gives it away.
///
/// The slack is the halo the page's own rendering leaves around every stroke it draws, over
/// the line's own capital height ([`NAMED_WIDTH_HALO`]): a narrow character — a stem, a point
/// — is a stroke wide and its halo is as wide again, while two characters set tight measure
/// half again what either of them does.
fn wider_than_its_name(run: &GlyphBox, whole: &Settled, line: glyphs::Line) -> bool {
    whole
        .named
        .and_then(|found| glyphs::cut_of_width(&found))
        .is_some_and(|cut| (run.width() as f32) > (cut + NAMED_WIDTH_HALO) * line.cap)
}

/// Whether this mark names a character a WORD is set with: a letter or a figure, or a bare
/// stem one of them is what it would be read as ([`glyphs::Named::letter`]).
fn names_a_character_of_a_word(mark: &Settled) -> bool {
    mark.named.is_some_and(|found| {
        found.ch.is_ascii_alphanumeric() || (found.open && found.letter.is_some())
    })
}

/// Whether `mark` is a character a division of a run may leave: a letter or a figure, or a
/// mark of punctuation whose ink really is that mark ([`LookInside::punctuation`]).
fn divides_into(mark: &Settled, punctuation: f32) -> bool {
    divides_into_named(mark.named, punctuation)
}

/// The same, for one READING of a mark: see [`divides_into`].
fn divides_into_named(named: Option<glyphs::Named>, punctuation: f32) -> bool {
    match named {
        Some(found) if found.ch.is_ascii_alphanumeric() => true,
        Some(found) => found.score >= punctuation,
        None => punctuation <= 0.0,
    }
}

/// Which readings of a run of ink the segmentation takes beside the run as it stands: the
/// cuts through the places its ink narrows, the run's own connected regions, or neither.
#[derive(Debug, Clone, Copy)]
struct LookInside {
    /// How many places inside the run — the deepest narrowings of its ink — the segmentation
    /// may cut it at. Zero leaves the run uncut.
    cuts: usize,
    /// How well every piece of a cut must be named for that cut to be taken at all.
    floor: f32,
    /// Whether every piece of a division must be a LETTER OR A FIGURE, and how closely a
    /// piece that is neither must be named for the division to be taken anyway.
    ///
    /// What a division separates is two characters of a word, and the words of a page are set
    /// with letters and figures: ink that divides into the marks of PUNCTUATION its pieces are
    /// shaped like — the diagonals of a `V`, the arcs of an `s`, the bowl and tail of a `g` —
    /// is one character, which is what it stays. A page sets punctuation of its own too, and
    /// sets it tight against the figures and letters beside it, so a piece that is a mark of
    /// punctuation is admitted where its ink really is that mark: it has to be named a clear
    /// margin better than the whole run was named as the character it is not
    /// ([`PUNCTUATION_PIECE_GAIN`]), and as closely as a piece of this line's own marks is
    /// ([`PIECE_MARK_MATCH`]). Zero admits any
    /// piece, which is what a run that names no character of a word is divided under.
    punctuation: f32,
    /// Whether the run's OWN name is a character of a word — a letter or a figure, or a stem
    /// one of them is what it would be read as ([`names_a_character_of_a_word`]).
    ///
    /// A run whose name is none of those is no reading of one character of a word, however
    /// closely its ink agrees with that character: so where a division of it leaves characters
    /// of a word, named as well as the line's own marks are, the division is the reading
    /// ([`cut_apart`]).
    character: bool,
    /// The run this look is into, where a cut taken here SETTLES that run's characters, so
    /// that [`join`] does not weigh its pieces against each other again: `Some` where the
    /// cut would be taken on the strength of the pieces' own names rather than on the run's
    /// width.
    settles: Option<usize>,
    regions: bool,
}

/// Name one mark, against this request's naming budget.
fn name(
    ink: &Ink,
    glyph: GlyphBox,
    line: glyphs::Line,
    budget: &Budget,
) -> Result<Settled, Unreadable> {
    budget.spend()?;
    Ok(Settled {
        named: glyphs::recognise(ink, &glyph, line),
        ink: ink.ink_in(&glyph),
        glyph,
        piece: None,
    })
}

/// Name one connected region of a run's ink, measuring the region's OWN pixels and not the
/// ink a mark beside it leaves inside the same rectangle.
fn name_region(
    ink: &Ink,
    region: &Region,
    line: glyphs::Line,
    budget: &Budget,
) -> Result<Settled, Unreadable> {
    budget.spend()?;
    Ok(Settled {
        named: glyphs::recognise_region(ink, region.glyph, line, &|x, y| region.holds(x, y)),
        ink: ink.ink_in_region(region),
        glyph: region.glyph,
        piece: None,
    })
}

/// Name one PIECE a cut leaves of the run `within`: the mark the piece's own columns hold,
/// named over the ink its strokes continue into past the cut as well ([`Ink::piece_in`]).
///
/// What the piece is WORTH to the segmentation is still measured over the ink of its own
/// columns, and the rectangle it reports is still that ink's: the continuation says which
/// character the piece is, not how much of the run it accounts for, so a cut cannot win by
/// counting the ink either side of it twice.
///
/// Which of the two readings names the piece: the one that takes in the crossing stroke,
/// since the stroke a cut severed is part of the character it was cut from — unless the
/// piece's OWN ink agrees with a character better, which is what the ink beside a COMPLETE
/// character says. A `T` whose bar runs on into the letter after it is a complete `T` either
/// way and agrees with it best over its own ink, while a `T` whose bar was cut short agrees
/// with the character the rest of it is shaped like no better than the whole of its bar agrees
/// with a `T`. Where the piece's own ink leaves the reading OPEN — a bare stem, which is what a
/// severed cross-stroke leaves — the crossing stroke settles it.
///
/// Both readings are reported, because which of them the ink IS is the question: see
/// [`Piece::instead`]. Neither is held to the WIDTH the face sets its character in: the ink a
/// division leaves either side of a cut is part of a character as often as it is one — the
/// crossbar a cut severed is the character's own, and the piece that keeps the stem of it
/// measures narrower than the face cuts that letter — so a piece whose ink agrees with a
/// character the face draws wider is still that character, and refusing it there leaves the
/// piece unnamed and the division untaken.
///
/// The naming itself, with this request's budget already charged for it: the pieces of a run
/// are named TOGETHER ([`named_together`]), so the whole set is charged against the budget
/// before any of it is named ([`Budget::spend_all`]) and one page costs the same count of
/// namings however they were shared out.
fn name_piece(
    ink: &Ink,
    glyph: GlyphBox,
    within: &GlyphBox,
    band: &InkLine,
    line: glyphs::Line,
) -> Piece {
    let own = glyphs::recognise(ink, &glyph, line);
    let crossing = ink
        .piece_in(glyph.x0, glyph.x1, within, band, Follow::of(line.cap))
        .filter(|piece| piece.glyph.width() > glyph.width())
        .and_then(|piece| {
            glyphs::recognise_region(ink, piece.glyph, line, &|x, y| piece.holds(x, y))
        });
    let (named, instead) = match (own, crossing) {
        // A piece whose own ink is NOTHING BUT A STEM is the ink of several characters at
        // once, the one whose cross-stroke the cut severed included, and the face that named
        // it draws that stem apart from no other ([`glyphs::Named::stems`]): so where the
        // stroke that crosses the cut names a character, that is what the piece is — the left
        // stem of a `D` whose bowl the cut severed is a stem and a `D` both, and it is the `D`
        // the page drew.
        //
        // A piece whose ink carries a stroke of its OWN keeps its own reading unless taking
        // the crossing stroke in agrees at least as closely: the ink beyond a piece's own
        // columns may be the stroke the cut severed, and it may as readily be the ink of the
        // character beside it — the leg of an `A`, the tail of a `Q`, the arm of an `L` the
        // page set tight against the letter after it — so a reading that takes it in and agrees
        // with its character LESS closely than the piece's own ink does is a reading of the
        // neighbour's ink. A mark the face draws with a serif, a tail or a flag is its own
        // character, and naming it off its neighbour's ink reports a character the page never
        // drew there.
        (Some(own), Some(crossing))
            if own.stems.holds(own.ch) || own.score <= crossing.score =>
        {
            (Some(crossing), Some(own))
        }
        (Some(own), crossing) => (Some(own), crossing),
        (None, crossing) => (crossing, None),
    };
    Piece {
        settled: Settled {
            named,
            ink: ink.ink_in(&glyph),
            glyph,
            piece: None,
        },
        instead,
    }
}

/// One PIECE of a cut run, named over both the ink that may be its own.
struct Piece {
    settled: Settled,
    /// The OTHER reading of the same ink, where the two differ: the piece's own columns alone
    /// where it was named over the stroke the cut severed as well, and that reading where it
    /// was named over its own columns.
    ///
    /// Which of the two the piece IS cannot be read off the ink of one piece: the ink beyond
    /// its own columns is the stroke the cut severed from it as readily as it is the character
    /// BESIDE it, and that is what [`cut_apart`] settles against the marks of the line.
    instead: Option<glyphs::Named>,
}

/// Whether the connected regions `found` of one run's ink, in reading order, stand SIDE BY
/// SIDE: more than one of them, each reaching columns the ones before it do not.
///
/// What it settles is whether ink that falls apart is one character's or several. A face draws
/// the marks it sets apart from a character's body — the dot of an `i` or a `j`, the bars of an
/// equals sign, the points of a colon — ABOVE or BELOW that body, in the character's own
/// columns, and draws no character as two marks set beside each other. So regions that each
/// begin and end further across the line than the one before are the marks of as many
/// characters: a figure the page set tight against the point of an amount, a solidus against
/// the figure after it, a letter whose ink reaches back under the letter before it.
///
/// Regions nested in one another's columns, or standing in the same ones, say nothing of the
/// kind, and a character whose own strokes really do stand apart side by side — the rings of a
/// percent sign, the ticks of a quotation mark, a stroke the page drew in two pieces — is kept
/// whole by the reading that accounts for the ink better ([`cut_apart`]).
fn set_side_by_side(found: &[Region]) -> bool {
    found.len() > 1
        && found
            .windows(2)
            .all(|pair| pair[0].glyph.x0 < pair[1].glyph.x0 && pair[0].glyph.x1 < pair[1].glyph.x1)
}

/// Read `whole`'s run apart into the marks that account for its ink best, and push what it
/// settles as onto `out`.
///
/// A run `look`ed inside may hold more than one character in either of two ways. Its
/// characters' strokes may TOUCH, with nothing but a narrowing of its ink between them — the
/// letters set tight, or the halo around them run together — and where exactly is settled by
/// NAMING: the columns where the run's ink narrows are the places it could be cut
/// ([`Ink::cut_candidates`]), and the run is cut into the sequence of pieces whose names
/// account for its ink best of all such sequences — found once, over the whole run, rather
/// than by halving it, since where one letter ends depends on where the letters after it do.
/// Or its characters may share COLUMNS without touching at all, which no cut separates, and
/// then the run's own connected regions are the marks ([`Ink::regions_in`]).
///
/// `whole` is the run named as it stands, and it is the reading that stands unless one of
/// the other two accounts for its ink better: the same ink either way, so what they are
/// compared on is how well it is named.
fn cut_apart(
    ink: &Ink,
    band: &InkLine,
    whole: Settled,
    line: glyphs::Line,
    look: LookInside,
    budget: &Budget,
    out: &mut Vec<Settled>,
) -> Result<(), Unreadable> {
    let run = whole.glyph;
    // What its ink falls into: its own CONNECTED regions, in reading order, which is the
    // order the marks of a line stand in whatever order the ink was walked in.
    let mut found = ink.regions_in(&run, band);
    found.sort_by_key(|region| (region.glyph.x0, region.glyph.x1));
    // Whether those regions stand SIDE BY SIDE, each reaching columns the others do not:
    // ink like that is more than one mark whatever single character its joined ink is shaped
    // like, so it is read by its regions however well the run itself was named
    // ([`set_side_by_side`]).
    let beside = set_side_by_side(&found);
    // Nothing about this run says it holds more than one character: it is the mark it was
    // named as.
    if look.cuts == 0 && !look.regions && !beside {
        out.push(whole);
        return Ok(());
    }
    // What its own CONNECTED regions name as, where its ink falls into more than one of
    // them: two characters whose boxes overlap but whose strokes never touch. A run that is
    // one region is the one mark `whole` already named.
    //
    // Every region has to stand as tall as a character of its line, for the reason a cut's
    // pieces do: ink that does not is part of ONE character — the dot of an `i`, the piece a
    // stroke that broke left behind — and reading such a run by its regions would report a
    // letter as the marks of punctuation its pieces are shaped like. What puts a broken
    // letter back together is [`join`]. Regions standing side by side are the exception the
    // same reason makes: the marks a face draws apart from a character's body stand in that
    // character's own columns, so a short region BESIDE the rest is no part of them — it is
    // the point of an amount or the comma of a number the page set tight against the figure
    // beside it.
    let mut regions: Vec<Settled> = Vec::new();
    let apart = found.len() > 1
        && (beside
            || found
                .iter()
                .all(|region| (region.glyph.height() as f32) >= MIN_PIECE_HEIGHT * line.cap));
    if (look.regions || beside) && apart {
        regions = named_together(&found, |region| name_region(ink, region, line, budget))?;
        // A run the recogniser names as a letter or a figure is a character of the line's
        // own text, and such a character does not divide into the marks of PUNCTUATION its
        // own strokes are shaped like — whether it divides at a narrowing of its ink or at a
        // break in it. So where a cut of this run would have to leave characters of a word
        // ([`LookInside::punctuation`]), so must a reading by its regions: the two diagonals
        // an `X` falls into when its crossing thins out are no two characters of a word.
        //
        // Regions standing SIDE BY SIDE are admitted whatever they name, because there what
        // says the run holds more than one mark is the ink and not the names: no face draws
        // one character as two marks beside each other. Which reading the run is read as is
        // still the one that accounts for its ink better, so a character whose own strokes
        // really do stand apart that way — the rings of a percent sign, the ticks of a quote,
        // a stroke the page drew in two pieces — stays the one character its joined ink is
        // named as.
        let punctuation = if beside { 0.0 } else { look.punctuation };
        if !regions
            .iter()
            .all(|region| divides_into(region, punctuation))
        {
            regions.clear();
        }
    }
    let regions_value = if regions.is_empty() {
        f32::MIN
    } else {
        regions.iter().map(Settled::value).sum()
    };
    // Where each piece may start: the run's own left edge, each place it could be cut, and
    // one past its right edge, so the piece from `starts[i]` to `starts[j] - 1` is the ink
    // between two of them.
    let mut starts = vec![run.x0];
    if look.cuts > 0 {
        starts.extend(
            ink.cut_candidates(&run, band, line, look.cuts)
                .into_iter()
                .map(|at| at + 1),
        );
    }
    starts.push(run.x1 + 1);
    let last = starts.len() - 1;
    let widest = glyphs::widest_glyph() * line.cap;
    let one_character = one_character(line.cap);
    // What a cut inside this run costs for the stroke it crosses: the cost that keeps a run
    // which could BE one character of its line whole, and the lesser one a run that could not
    // is divided under ([`CUT_COST_DIVIDED`]). A run the recogniser named a LETTER OR A FIGURE
    // and no wider than one character of its line can measure is such a run; everything else
    // holds more than one character whatever single character its joined ink is shaped like.
    let cut_cost = if whole
        .named
        .is_some_and(|found| found.ch.is_ascii_alphanumeric())
        && (run.width() as f32) <= one_character
    {
        CUT_COST
    } else {
        CUT_COST_DIVIDED
    };
    // The best-named sequence of pieces from each start onwards, found from the right so
    // each piece is named once.
    let mut best = vec![f32::MIN; starts.len()];
    let mut then = vec![last; starts.len()];
    let mut named: Vec<Option<Settled>> = vec![None; starts.len()];
    best[last] = 0.0;
    // A run with no place to be cut inside it leaves `best[0]` where it started, so the cut
    // reading of such a run is worth nothing and the other two settle it.
    if starts.len() >= 3 {
        // WHICH pieces of the run the segmentation weighs, settled before any of them is
        // named: a piece is considered for where it stands and how wide it is — facts about
        // the run's own ink and about how wide a character of this line can be — so the whole
        // set is known in advance and its pieces are named SIDE BY SIDE ([`named_together`]).
        // The sequence is then chosen over those names in the same order a reading one piece
        // at a time takes them in, so the division it settles on is the same one.
        let considered: Vec<(usize, usize, GlyphBox)> = (0..last)
            .rev()
            .flat_map(|from| {
                let mut pieces: Vec<(usize, usize, GlyphBox)> = Vec::new();
                for to in from + 1..=last {
                    let width = (starts[to] - starts[from]) as f32;
                    // Too wide to be one character: and, since the pieces only grow from
                    // here, so is every piece after it — unless nothing narrower was found at
                    // all, in which case this one piece carries the rest of the run.
                    if width > widest && to > from + 1 {
                        break;
                    }
                    let Some(piece) = ink.mark_in(starts[from], starts[to] - 1, band) else {
                        continue;
                    };
                    // A cut separates two characters of the line's own text, and both of them
                    // stand as tall as such a character: a piece shorter than that is part of
                    // ONE character — the bar of a T, the arm of an L — and cutting there
                    // would read a letter as two marks of punctuation.
                    if (piece.height() as f32) < MIN_PIECE_HEIGHT * line.cap {
                        continue;
                    }
                    pieces.push((from, to, piece));
                }
                pieces
            })
            .collect();
        // One naming per piece, charged for the whole set before the set is named, which is
        // the count a reading one piece at a time charges.
        budget.spend_all(considered.len())?;
        let found_in = named_together(&considered, |(_from, _to, piece)| {
            Ok(name_piece(ink, *piece, &run, band, line))
        })?;
        for ((from, to, _piece), found) in considered.iter().zip(found_in) {
            let (from, to) = (*from, *to);
            // A cut separates two characters of this line, and a character of this line
            // is named as well as the line's own marks are, and is a character a word is
            // set with where the cut is taken on the naming alone: a piece that is
            // neither is no character of a word, so the cut that would leave it is not
            // taken (see [`LookInside::floor`] and [`LookInside::punctuation`]).
            let a_character = |named: Option<glyphs::Named>| {
                named.is_some_and(|found| found.score >= look.floor)
                    && divides_into_named(named, look.punctuation)
            };
            let mut piece = found.settled;
            if !a_character(piece.named) {
                // The ink beyond a piece's own columns is the stroke the cut severed from
                // it as readily as it is the character BESIDE it ([`Piece::instead`]), and
                // no agreement measured over one piece says which. Where one of the two
                // readings is a character of THIS LINE and the other is not, that is the
                // piece's character: the line's own marks are the evidence. Without it the
                // bars an `E` leaves standing in the columns of the letter after it name
                // that letter after the two of them together, the piece falls short of what
                // the line's marks match at, and the division that would have separated
                // them is never taken — so the two letters are reported as the one
                // character their joined ink is shaped like.
                match found.instead.filter(|instead| a_character(Some(*instead))) {
                    Some(instead) => piece.named = Some(instead),
                    None => continue,
                }
            }
                // What the cut at the END of this piece costs: the STROKE it crosses. Two
                // characters whose ink runs together are bridged by the halo anti-aliasing
                // leaves around their strokes, which is little ink past the floor that tells
                // ink from ground; the inside of one character — the middle of an M, the
                // waist of an S — is a stroke, which is all of it. Charging the cut for what
                // it crosses is what keeps a letter whole where the page gives both.
                //
                // Over the line's own CAPITAL HEIGHT, because that is what a piece is worth
                // measured in: a piece's value is the ink of a whole character ([`Settled::
                // value`]), which grows with the square of the size the page is set at,
                // while the stroke one column crosses grows with the size itself. Charging
                // the column alone would make a cut through the middle of a character free
                // on a page set large and dear on the same page set small, so a crossing
                // stroke is charged as the ink it would lay down over a character's own
                // height.
                //
                // Charged for the stroke the cut crosses and not for the cut itself, so that
                // two characters the page drew TOUCHING can be divided at all: where their
                // ink really runs together every division of the run crosses some stroke, and
                // what tells the division between two characters from a cut through the middle
                // of one is how much of a stroke each crosses.
                //
                // And never for LESS than one stroke of the line's own face, where the stroke the
                // cut crosses BRIDGES the ink either side of it ([`LEAST_STROKE_SEVERED`],
                // [`Ink::a_body_stands_either_side`]): what the column carries of a stroke is as
                // much a measure of how thin the face drew it, and of how much of its edge the
                // floor took off, as of how much of a character the cut divides. Charging the
                // column alone makes a cut across the ARCH of a letterform — the shoulder an `n`,
                // an `m` or an `h` carries one thin stroke of at the raster a document's own text
                // is set at, with a stem of the same letter either side of it — the cheapest cut
                // of that run, so the letter is divided into the narrower letterforms its stems
                // and shoulders are shaped like.
                //
                // A stroke that bridges NOTHING is a different stroke: a letter reaches its arm,
                // its bar or its crossbar over the mark of punctuation the page set tight against
                // it, and on the far side of that stroke stands a point, a comma or a colon — a
                // mark of a cell or two and no body of a character at all. There what the cut
                // crosses is what that column carries and no more. Charging a whole stroke of the
                // face there costs the division between the letter and that mark more than either
                // character is worth, so the two are reported as the one character their joined
                // ink is shaped like and the punctuation the page drew is dropped.
                //
                // And the floor stands for a PART of a stroke the floor that tells ink from ground
                // took off, so it is never charged as more than as much again as the column really
                // carries: what bridges two letters set tight is the halo their own rendering
                // leaves between them, a hair of ink nowhere near a stroke's weight, and a whole
                // stroke charged there costs their division more than either letter is worth — so
                // such a pair would be reported as the one character their joined ink is shaped
                // like, exactly as the mark of punctuation above would be dropped.
                let crossed = if to == last {
                    0.0
                } else {
                    let at = starts[to] - 1;
                    let carried = ink.stroke_in_column(at, band);
                    let severed = if ink.stroke_crosses_column(at, band)
                        && ink.a_body_stands_either_side(at, &run, band, line.cap)
                    {
                        // The floor stands for the part of a thin stroke the floor that tells
                        // ink from ground took off the column, so it can stand for at most as
                        // much again as the column really carries: a column carrying a hair of
                        // ink carries a hair of a stroke, however thin the face's own strokes
                        // are, and charging a whole one there costs the division between two
                        // characters the page set tight more than either of them is worth.
                        carried.max((LEAST_STROKE_SEVERED * line.cap).min(2.0 * carried))
                    } else {
                        carried
                    };
                    cut_cost * severed * line.cap
                };


                let value = piece.value() - crossed + best[to];
                if value > best[from] {
                    best[from] = value;
                    then[from] = to;
                    named[from] = Some(piece);
                }
        }
    }
    let cuts_value = best[0];
    // The run stands as it is unless being read apart accounts for its ink better, by the
    // margin a cut has to gain ([`CUT_GAIN`]) — the same ink either way, so what the three
    // readings are compared on is how well they name it.
    //
    // Unless the run holds MORE THAN ONE character whatever the single character its joined
    // ink happens to be shaped like — two letters set tight are shaped like a third as often
    // as not — and a division of it says what those characters are. Two things say that a run
    // is not one character:
    //
    // * it is wider than one character of this line can be. No face sets a character wider
    //   than the widest the bank holds a template for, over the line's own capitals and the
    //   halo the page's rendering leaves around a stroke ([`one_character`]), so ink wider
    //   than that is more than one character and any division of it that names characters at
    //   all stands in its place;
    // * its own name is no character of a WORD ([`LookInside::character`]) while a division of
    //   it leaves nothing but characters of one, each named as well as the line's own marks
    //   are ([`LookInside::floor`]). The words of a page are set with letters and figures, so a
    //   run named a brace, a solidus or a percent sign is no reading of one character of a
    //   word, and the punctuation a page really sets does not divide that way: what the pieces
    //   of a point, a colon or a percent sign are shaped like is more punctuation.
    //
    // Reporting such a run as one character reports a character the page never drew, which is
    // the one thing a reading may not do. A run nothing divides is still read as it stands,
    // whatever it names.
    let divides_into_characters = || {
        let mut at = 0usize;
        while at < last {
            match named[at] {
                Some(piece) if names_a_character_of_a_word(&piece) => at = then[at],
                _ => return false,
            }
        }
        true
    };
    let held_apart = cuts_value > f32::MIN
        && ((run.width() as f32) > one_character
            || (!look.character && divides_into_characters()));
    let standing = if held_apart {
        f32::MIN
    } else {
        whole.value() + CUT_GAIN * whole.ink
    };
    if standing >= cuts_value.max(regions_value) {
        out.push(whole);
        return Ok(());
    }
    if regions_value >= cuts_value {
        out.extend(regions);
        return Ok(());
    }
    let mut at = 0usize;
    while at < last {
        let Some(piece) = named[at] else {
            break;
        };
        out.push(Settled {
            // Where this cut settles the run's characters, its pieces carry the run they came
            // out of, so [`join`] does not put them back together.
            piece: look.settles,
            ..piece
        });
        at = then[at];
    }
    Ok(())
}

/// Join the neighbouring pieces of `marks` that are one character's ink: what a stroke that
/// broke apart leaves.
///
/// Two marks closer than a letter's own side bearing, at least one of them too narrow to be
/// a character of this line, can be one character whose stroke broke. Where BOTH are too
/// narrow to be characters the pieces are joined wherever the whole accounts for their ink
/// better than either does; where only one is, the narrow one may be a narrow CHARACTER set
/// tight against its neighbour instead, and what tells the two apart is whether the joined
/// ink NAMES a character at least as well as the worse of the two is named ([`joined`]).
///
/// A piece belongs to the character it broke off, and that character stands on EITHER side of
/// it: the upper arc a `3` leaves when its waist falls under the floor that tells ink from
/// ground stands before the rest of that figure, and the arm of a `Y` whose apex thinned out
/// stands after the rest of that letter. So the pairs are weighed against each other rather
/// than read left to right: the pair whose joined ink accounts for most of itself is joined,
/// then the pairs its join changed are weighed again, until no pair is left to join. A pass
/// that only ever joined a piece to the mark BEFORE it would report the piece of a letter
/// that broke on its left as the mark of punctuation that piece is shaped like.
///
/// Each pair is named once and re-named only when a join changes it, so the naming this
/// costs grows with the marks of the line rather than with their square.
fn join(
    ink: &Ink,
    band: &InkLine,
    marks: Vec<Settled>,
    line: glyphs::Line,
    budget: &Budget,
) -> Result<Vec<Settled>, Unreadable> {
    let mut marks = marks;
    // What each neighbouring pair is worth joined, `pairs[at]` being the pair of `marks[at]`
    // and the mark after it: `None` where that pair is not one character's ink. The line's
    // pairs do not depend on one another, so they are named side by side
    // ([`named_together`]); the joins themselves are then taken one at a time, since each one
    // changes the pairs around it.
    let at_first: Vec<usize> = (0..marks.len().saturating_sub(1)).collect();
    let mut pairs: Vec<Option<Joined>> = named_together(&at_first, |at| {
        joined(ink, band, &marks[*at], &marks[*at + 1], line, budget)
    })?;
    while let Some(at) = best_join(&pairs) {
        // The pair stands as one mark, and the pairs either side of it are pairs of that
        // mark now, so they are weighed again.
        let Some(found) = pairs[at].take() else {
            break;
        };
        marks[at] = found.mark;
        marks.remove(at + 1);
        pairs.remove(at);
        if at > 0 {
            pairs[at - 1] = joined(ink, band, &marks[at - 1], &marks[at], line, budget)?;
        }
        if at < pairs.len() {
            pairs[at] = joined(ink, band, &marks[at], &marks[at + 1], line, budget)?;
        }
    }
    Ok(marks)
}

/// Two neighbouring marks read as ONE mark, and how much of itself that reading accounts
/// for beside the better of the two.
#[derive(Debug, Clone, Copy)]
struct Joined {
    mark: Settled,
    gain: f32,
}

/// Which pair of [`join`]'s accounts for most of its own ink, or `None` where no pair is to
/// be joined at all.
fn best_join(pairs: &[Option<Joined>]) -> Option<usize> {
    pairs
        .iter()
        .enumerate()
        .filter_map(|(at, found)| found.map(|found| (at, found.gain)))
        .fold(None, |held: Option<(usize, f32)>, (at, gain)| {
            match held {
                Some((_, best)) if best >= gain => held,
                _ => Some((at, gain)),
            }
        })
        .map(|(at, _)| at)
}

/// `before` and `after` named as one mark, where their ink is one character's.
fn joined(
    ink: &Ink,
    band: &InkLine,
    before: &Settled,
    after: &Settled,
    line: glyphs::Line,
    budget: &Budget,
) -> Result<Option<Joined>, Unreadable> {
    // Only PIECES are joined: two marks each as wide as a character of this line are two
    // characters, and two marks a letter's own side bearing apart are two marks. Which of
    // the two is the piece is not asked — a stroke breaks off either side of a letter.
    //
    // Two pieces one CUT settled are not weighed against each other again: that cut was taken
    // because each of them names a character of this line better than the whole run named
    // one, which is the same comparison this would answer the other way (see
    // [`Settled::piece`]).
    let settled = before.piece.is_some() && before.piece == after.piece;
    let narrow = |mark: &Settled| (mark.glyph.width() as f32) <= MAX_PIECE_WIDTH * line.cap;
    let piece = narrow(before) || narrow(after);
    let close = (after.glyph.x0.saturating_sub(before.glyph.x1 + 1) as f32)
        <= MAX_PIECE_GAP * line.cap;
    let fits = ((after.glyph.x1 + 1).saturating_sub(before.glyph.x0) as f32)
        <= glyphs::widest_glyph() * line.cap;
    if settled || !(piece && close && fits) {
        return Ok(None);
    }
    let Some(together) = ink.mark_in(before.glyph.x0, after.glyph.x1, band) else {
        return Ok(None);
    };
    let together = name(ink, together, line, budget)?;
    // How much of the joined ink the one mark accounts for, beside the marks it is made of:
    // the same ink either way, so what the two readings are compared on is how well that ink
    // is named ([`Settled::value`]).
    //
    // Which marks it is weighed against is what the two readings ARE. Where both marks name a
    // CHARACTER OF A WORD — a letter or a figure, or a stem a word's own letter is what it
    // would be read as ([`glyphs::Named::letter`]) — both readings are readings of the whole
    // ink, one character or two, so the join is weighed against BOTH of them: weighing it
    // against the better one alone would join any two characters whose ink one character
    // middlingly fits, since one mark named over twice the ink is worth more than either of
    // them however well each was named. Where a mark names no character of a word — a
    // diagonal, a brace, ink that named nothing at all — it is no reading of its own but a
    // piece of something, and the join is weighed against the better of the two, which is
    // what tells a letter whose stroke broke from a narrow character the face set tight
    // against its neighbour.
    let character = names_a_character_of_a_word;
    let gain = if character(before) && character(after) {
        together.value() - (before.value() + after.value())
    } else {
        together.value() - before.value().max(after.value())
    };
    // Where BOTH marks are too narrow to be characters of this line, the ink can be one
    // character's, broken in two — the diagonals a `V` falls into when its apex thins out,
    // the bar and the stem of a broken `T` — and the pieces are joined wherever the whole
    // accounts for that ink better than the marks it is made of do.
    if narrow(before) && narrow(after) && gain > 0.0 {
        return Ok(Some(Joined {
            mark: together,
            gain,
        }));
    }
    // Where only ONE of them is narrow, that one is either a narrow CHARACTER the face set
    // tight against its neighbour — an `I`, a `1`, a point — or a piece that broke off it.
    // Two things have to hold for it to be a piece. The joined ink must be named at least as
    // well as the worse of the two is: the pieces of a letter whose stroke broke name that
    // letter at least that well, while two characters the face set tight are each named well
    // and their joined ink is named worse than both, since one character's ink is not read as
    // well as either of two characters' is. Going by the score of the pieces alone would
    // report a mark the page never drew: what a thin stroke falling under the floor that
    // tells ink from ground leaves is the ends of the strokes it joined, and those agree
    // closely with the punctuation they are shaped like. And the join must account for the
    // ink BETTER than the two marks do, the same test the pieces of a broken stroke are
    // joined by: without it a point the face set tight against the figure beside it — the
    // point of an amount — would be swallowed into that figure, which is named well over
    // nearly all of the joined ink however little of it the point is.
    //
    // A part that names nothing counts as named at nothing, so ink that matched no glyph is
    // joined into the character beside it wherever the joined ink names one.
    let scored = |mark: &Settled| mark.named.map_or(0.0, |found| found.score);
    let whole = together
        .named
        .is_some_and(|found| found.score >= scored(before).min(scored(after)));
    if !whole || gain <= 0.0 {
        return Ok(None);
    }
    Ok(Some(Joined {
        mark: together,
        gain,
    }))
}

/// One line's recognised text, and the scores it was recognised with.
struct RenderedLine {
    text: String,
    score_total: f32,
    score_count: usize,
    /// How much of the line's ink was named, and how well: the ink of each named mark of a
    /// word of several characters, weighted by how far its match beat
    /// [`glyphs::MIN_MATCH`].
    named_ink: f32,
    /// The same over EVERY word of the line, a word of one character included: see
    /// [`PageRead::read_share`].
    read_ink: f32,
    /// The line's words, in reading order: one per run of glyphs the text does NOT
    /// separate with a space or a tab, so `words[k]` is the k-th whitespace-separated
    /// word of `text`.
    words: Vec<WordRun>,
}

/// One word's measured ink, in page pixels, and the scores its characters matched with.
struct WordRun {
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
    score_total: f32,
    score_count: usize,
    /// How much of the page's ink this word's characters were named from, and how well:
    /// each mark's ink weighted by how far its match beat [`glyphs::MIN_MATCH`].
    named_ink: f32,
}

impl WordRun {
    /// A word starting at `glyph`.
    fn starting_at(glyph: &GlyphBox, score: f32, named_ink: f32) -> Self {
        Self {
            x0: glyph.x0,
            x1: glyph.x1,
            y0: glyph.y0,
            y1: glyph.y1,
            score_total: score,
            score_count: 1,
            named_ink,
        }
    }

    /// Take `glyph` into this word.
    fn extend(&mut self, glyph: &GlyphBox, score: f32, named_ink: f32) {
        self.x0 = self.x0.min(glyph.x0);
        self.x1 = self.x1.max(glyph.x1);
        self.y0 = self.y0.min(glyph.y0);
        self.y1 = self.y1.max(glyph.y1);
        self.score_total += score;
        self.score_count += 1;
        self.named_ink += named_ink;
    }

    /// This word's ink as it sits on the page it was submitted as, whichever turn of that
    /// page it was read at: the box enclosing the ink, and the outline of the marks.
    fn marks(&self, ink: &Ink, orientation: Orientation) -> Marks {
        ink.marks(self.x0, self.x1, self.y0, self.y1, orientation)
    }
}

impl RenderedLine {
    /// This line's measurements, as fractions of the page as it was SUBMITTED: the extent
    /// and the outline of each word's own ink, and the score each was recognised with.
    fn measured(&self, ink: &Ink, orientation: Orientation) -> MeasuredLine {
        MeasuredLine {
            confidence: percentage(self.score_total, self.score_count),
            words: self
                .words
                .iter()
                .map(|run| MeasuredWord {
                    marks: run.marks(ink, orientation),
                    confidence: percentage(run.score_total, run.score_count),
                })
                .collect(),
        }
    }
}

/// Read the marks of one line whose character the ink left in doubt in the face that line is
/// SET IN, where its own marks agree on one.
///
/// The recogniser's bank holds every character in a few dozen faces, and over that many cuts
/// of a letterform SOME face of the wrong character fits a mark that was drawn small or
/// blurred a hair better than the right character's own face does. Which of two characters a
/// mark is cannot be settled by a hair measured across DIFFERENT faces — that says which of
/// the bank's faces stands nearer the page, not which character the ink is — so where the two
/// stand that close, the face the rest of the line was read from settles it: the marks of a
/// line are cut by ONE face, so the face most of them were named from is the line's, and that
/// face's own reading of the ink is the line's reading ([`ANOTHER_FACE`]).
///
/// WHICH marks are read again: the ones named from another face than the line's whose ink
/// names a character a WORD is set with, since those are the marks the line's own text is made
/// of and a letter or a figure is what the line's face has to say something about. A mark the
/// ink names as a mark of punctuation is left as it stands — a page sets punctuation of its
/// own, and what mark it is is its own ink's to say — and so is a mark the line's face draws as
/// no character of a word. Only the one face is measured against those marks, which is a
/// fraction of a comparison against the bank each, and at most one per mark the line was
/// already named with — so what this costs is bounded by the naming the page has already
/// spent ([`MAX_NAMINGS_PER_PAGE`]) rather than by anything a request can grow.
fn settle_faces(ink: &Ink, marks: &mut [Settled], line: glyphs::Line) {
    let Some(face) = line_face(marks) else {
        return;
    };
    for mark in marks.iter_mut() {
        let Some(found) = mark.named else {
            continue;
        };
        if found.face == Some(face) || !names_a_character_of_a_word(mark) {
            continue;
        }
        let Some(instead) = glyphs::recognise_in_face(ink, &mark.glyph, line, face, found.ch)
        else {
            continue;
        };
        // What the line's own face makes of the ink, against what the BANK made of it and
        // against what the same face makes of the bank's own character. The line's face has to
        // agree with the ink at least as closely as the character the bank named it does — the
        // bank measures every cut of every character, so a single face of it agreeing better
        // than that means the bank's reading was not the closest agreement at all but the one
        // its sharp ink settled ACROSS faces — and a clear margin more closely than the same
        // face's own cut of that character ([`ANOTHER_FACE`]), which is the one comparison of
        // two characters that is made inside the face the line is set in.
        if instead.named.ch.is_ascii_alphanumeric()
            && instead.named.ch != found.ch
            && instead.named.score >= found.score
            && instead.named.score - instead.held >= ANOTHER_FACE
        {
            mark.named = Some(instead.named);
            continue;
        }
        // Where the two faces read the ink as the FIGURE and the LETTER of ONE LETTERFORM —
        // the ring of a nought against the ring of a round capital, the spine of a five
        // against the spine of an ess — they disagree about which CLASS the mark belongs to
        // and not about its shape, which is the one question a mark's own ink cannot answer
        // ([`glyphs::Alike`]): the two characters are the same letterform at two proportions,
        // and the proportions a monospaced cut sets them at are not the proportions a
        // proportional cut does. So the class is left to the WORD the mark stands in
        // ([`settle_stems`]), exactly as it is for a mark whose own ink met the two alike —
        // every character of a number is a figure, and anywhere else the reading the ink
        // settled stands.
        //
        // The line's face still has to describe this ink at all, within the margin two cuts of
        // one letterform differ by ([`ANOTHER_FACE`]): a face standing further from the mark
        // than that is a face the line is not set in, and nothing about it says what the mark
        // belongs to.
        if instead.named.score >= found.score - ANOTHER_FACE {
            if let Some(pair) = glyphs::one_letterform(found.ch, instead.named.ch) {
                mark.named = Some(found.between_classes(pair));
            }
        }
    }
}

/// Read again the marks of one line that were named a character drawn with a MARK OF ITS OWN
/// beside its stem while their own ink is a BARE STEM, where the LINE's own marks show that the
/// rendering kept such marks.
///
/// A face draws its `i` and its `j` as a stem with a dot standing clear above it, and a page's
/// rendering can run that dot into the stem it belongs to and leave ink shaped exactly like the
/// bare stem of an `l`: so whether ink that is one unbroken stroke is the character drawn with a
/// dot cannot be read off that ink at all ([`glyphs::recognise_as_drawn`]). What answers it is
/// the LINE the mark stands on. A line is set in one face at one size and drawn by one renderer,
/// so what that rendering did to the dot of one of its letters it did to every dot of the line:
/// where the line carries a LETTER whose ink really does fall into a dot and a stem, the
/// rendering kept its dots, and a mark of the same line whose ink is a bare stem is not a letter
/// drawn with one — it is one of the characters the face cuts as that bare stem, which of them
/// being the word's to settle ([`glyphs::STEMS`], [`settle_stems`]).
///
/// Where no mark of the line shows such a dot, nothing says the rendering kept them and every
/// reading stands as the ink named it: a page set at a raster so small that its dots merged with
/// their stems is read as the letters it drew.
///
/// What this costs: one naming per mark of the line whose ink is a bare stem that was named a
/// letter drawn with a dot, which is at most one per mark the line was already named with — so
/// it is bounded by the naming the page has already spent ([`MAX_NAMINGS_PER_PAGE`]) rather
/// than by anything a request can grow.
fn settle_dots(ink: &Ink, marks: &mut [Settled], line: glyphs::Line) {
    let kept_its_dots = marks
        .iter()
        .filter_map(|mark| mark.named)
        .any(|found| found.drawn_apart);
    if !kept_its_dots {
        return;
    }
    for mark in marks.iter_mut() {
        if mark.named.is_none_or(|found| !found.named_apart) {
            continue;
        }
        if let Some(found) = glyphs::recognise_as_drawn(ink, &mark.glyph, line) {
            mark.named = Some(found);
        }
    }
}

/// Which face of the bank the marks of one line were READ FROM, where enough of them agree on
/// one: the face that named most of them, and of two faces that named as many the one its
/// marks agreed with more closely.
///
/// `None` where no face named as many as a word's worth of the line's marks
/// ([`MIN_FACE_MARKS`]): a line read from a face here and a face there is a line whose own
/// face this bank does not hold, and nothing about it says what any of its marks should have
/// been read as instead.
fn line_face(marks: &[Settled]) -> Option<usize> {
    let mut votes: Vec<(usize, usize, f32)> = Vec::new();
    for found in marks.iter().filter_map(|mark| mark.named) {
        let Some(face) = found.face else {
            continue;
        };
        match votes.iter_mut().find(|(held, _, _)| *held == face) {
            Some((_, count, weight)) => {
                *count += 1;
                *weight += found.score;
            }
            None => votes.push((face, 1, found.score)),
        }
    }
    votes
        .into_iter()
        .filter(|(_, count, _)| *count >= MIN_FACE_MARKS)
        .reduce(|held, found| {
            if (found.1, found.2) > (held.1, held.2) {
                found
            } else {
                held
            }
        })
        .map(|(face, _, _)| face)
}

/// The characters of the named marks of one line, with the ones a BARE STEM could be
/// resolved by the characters beside them.
///
/// A stem with nothing else to it is the same ink in `I`, `l`, `1` and `|`: which of them a
/// face draws that way differs from face to face — a serif on the capital, a tail on the
/// letter l, a flag on the figure one, none of them on the bar — so a mark that is nothing
/// but a stem cannot be told apart by its shape, and the comparison that named it had to
/// pick one of the four. What tells them apart is what stands beside it in its own word,
/// which is how a reader tells them apart too: a stem next to figures is the figure, a stem
/// next to small letters is the small letter — except at the start of a word, where it is
/// the capital that begins it — and a stem next to capitals is the capital. A stem standing
/// in no word at all is left as it was named: nothing says it is a letter.
///
/// A mark INSIDE a word is a letter or a figure, since that is what the words of a page are
/// set with — a BAR is not one of them, it is what a rule or a separator is drawn as — so an
/// open reading there is read as the best letter or figure the mark's ink could be
/// ([`glyphs::Named::letter`]). Only where that is itself one of the stems do the characters
/// beside it settle which of them it is: a mark whose ink names a character of its own is
/// that character, however nearly a stem the face draws it — the `t` of a face whose crossbar
/// barely reaches past its own stem.
///
/// The bare stems are one case of the SAME rule, which the word settles the same way: a face
/// cuts its figures and its letters from one set of letterforms, so a mark whose ink meets a
/// figure and a letter alike ([`glyphs::Alike`]) — its `0` against its `O`, its `5` against
/// its `S` — is read as the figure where the word it stands in is a NUMBER, since every
/// character of a number is a figure. Which of the two it is anywhere else is the ink's to
/// say, off the width the face sets each of them at ([`glyphs::set_apart`]).
///
/// Which CLASS a letterform belongs to is the one question a mark's own ink cannot answer, so
/// inside a word the line settles as a NUMBER the class is the WORD's — not the side of a hair
/// of agreement the comparison that named the mark came down on. Two marks are read that way,
/// and both are read as the figure of the letterform the ink named rather than as some other
/// character:
///
/// * one named as a bare stem, whichever of them the face's own cut of it came nearest: the
///   capital i, the small l and the figure one are the one letterform, and inside a number
///   that letterform is the figure one;
/// * one standing in a CELL of that number — between two marks the ink named figures
///   outright, with nothing between them and it — whose letterform the face cuts a figure
///   from as well ([`glyphs::figure_cut_from`]), where the word is written as a number on
///   more than those two marks ([`FIGURES_OF_A_NUMBER`]). A mark that OPENS a word, or that
///   ends one, is not in a cell of its number, and two figures around one letter are no
///   number: what lies beyond such a mark was never measured, so the ink's own reading of it
///   stands and a token that sets letters against figures — a part number, a plate, a model —
///   is read as it was drawn.
fn settle_stems(marks: &[Settled], separated: &[(usize, Separation)]) -> Vec<(char, f32)> {
    let mut named: Vec<(char, f32)> = separated
        .iter()
        .filter_map(|(at, _)| marks[*at].named)
        .map(|found| (found.ch, found.score))
        .collect();
    let letters: Vec<Option<char>> = separated
        .iter()
        .filter_map(|(at, _)| marks[*at].named)
        .map(|found| found.letter)
        .collect();
    let open: Vec<bool> = separated
        .iter()
        .filter_map(|(at, _)| marks[*at].named)
        .map(|found| found.open)
        .collect();
    // Which marks the ink left undecided between the two LETTER stems: the capital i and the
    // small l are one bare stem in a face that gives neither a serif nor a tail, and nothing
    // about such a mark's shape says which of them it is.
    let undecided: Vec<bool> = separated
        .iter()
        .filter_map(|(at, _)| marks[*at].named)
        .map(|found| found.stems.holds('I') && found.stems.holds('l'))
        .collect();
    // Which marks the ink left undecided between a FIGURE and a LETTER drawn from the one
    // letterform: see [`glyphs::Alike`].
    let alike: Vec<Option<(char, char)>> = separated
        .iter()
        .filter_map(|(at, _)| marks[*at].named)
        .map(|found| found.alike.both())
        .collect();
    // The words of the line: runs of marks nothing separates.
    let mut from = 0usize;
    for step in 1..=separated.len() {
        if step < separated.len() && separated[step].1 == Separation::None {
            continue;
        }
        let word = from..step;
        from = step;
        if word.len() < 2 {
            continue;
        }
        // Which CLASS the marks the ink left between a figure and a letter belong to
        // ([`glyphs::Alike`]), FIRST: what the bare stems below are read against is the
        // characters of the word, so the characters of the word are settled before them — a
        // stem beside a figure is the figure, and whether what stands beside it is a figure is
        // exactly what this settles.
        //
        // What settles them is whether the word is a NUMBER: a word set from nothing but
        // figures, the marks a number is written with ([`NUMBER_MARKS`]) and the marks the ink
        // left undecided IS a number, and every character of a number is a figure — which is
        // how a reader tells a nought from a round capital inside an amount or a date at all.
        //
        // Only that way round. A word that holds LETTERS is no reason to read a figure standing
        // in it as a letter: the words a document is set from include identifiers, plates, part
        // numbers and tokens that mix the two, so what a figure among letters is, is the ink's
        // to say ([`glyphs::set_apart`]) and the word has nothing to add to it.
        //
        // The ink naming a mark a letter OUTRIGHT settles no more about its class than a hair
        // of agreement does: what either of them measures is the LETTERFORM, and which class a
        // letterform belongs to is the question the word answers ([`class_of`] below) — for a
        // mark named as a bare stem, and for one standing in a CELL of the word's number.
        //
        // A mark whose shape left WHICH CHARACTER it is open is not one of these: a bare stem is
        // the capital i, the small l and the figure one at once, and which of the three it is,
        // is what the pass below reads off the word — a question about the letterform and not
        // about the class, which naming the class again would answer twice and differently.
        let holds = |which: &dyn Fn(char) -> bool| {
            word.clone().any(|other| {
                !open[other] && alike[other].is_none() && which(named[other].0)
            })
        };
        // Whether the ink named this mark a FIGURE outright: what says the word it stands in
        // is a number at all, and what a neighbouring cell of that number is told by.
        let a_figure =
            |at: usize| !open[at] && alike[at].is_none() && named[at].0.is_ascii_digit();
        // Whether the word is written as a NUMBER on more than the two marks standing either
        // side of one in doubt: it carries a mark a number is written with ([`NUMBER_MARKS`]),
        // or [`FIGURES_OF_A_NUMBER`] marks the ink named figures outright.
        let written_as_a_number = word.clone().filter(|other| a_figure(*other)).count()
            >= FIGURES_OF_A_NUMBER
            || word.clone().any(|other| {
                !open[other]
                    && alike[other].is_none()
                    && NUMBER_MARKS.contains(&named[other].0)
            });
        // Which figure the WORD has to settle this mark as, where the ink left its class to
        // the word: see the rule above. `None` for a mark whose class the ink itself settled.
        let class_of = |at: usize| -> Option<char> {
            if glyphs::STEMS.contains(&named[at].0) {
                return Some('1');
            }
            // In a CELL of the number: between two marks the ink named figures outright, with
            // nothing between them and it (every mark of a word past its first is joined to
            // the one before it, which is what made the word one word).
            let in_a_cell = written_as_a_number
                && at > word.start
                && at + 1 < word.end
                && a_figure(at - 1)
                && a_figure(at + 1);
            in_a_cell
                .then(|| glyphs::figure_cut_from(named[at].0))
                .flatten()
        };
        let class_settled: Vec<Option<char>> = word.clone().map(class_of).collect();
        let a_number = (holds(&|ch: char| ch.is_ascii_digit())
            || holds(&|ch: char| NUMBER_MARKS.contains(&ch)))
            && word.clone().all(|other| {
                open[other]
                    || alike[other].is_some()
                    || class_settled[other - word.start].is_some()
                    || named[other].0.is_ascii_digit()
                    || NUMBER_MARKS.contains(&named[other].0)
            });
        if a_number {
            for at in word.clone() {
                // The class the word settled, for a mark whose letterform the ink named and
                // whose class it could not.
                if let Some(figure) = class_settled[at - word.start] {
                    named[at].0 = figure;
                    continue;
                }
                if open[at] {
                    continue;
                }
                let Some((figure, _)) = alike[at] else {
                    continue;
                };
                named[at].0 = figure;
            }
        }
        for at in word.clone() {
            // Only a mark whose own shape left the reading open is read off its
            // neighbours: where the face told the stems apart, the shape decides.
            if !open[at] {
                continue;
            }
            // The punctuation a NUMBER is written with ([`NUMBER_MARKS`]) — the point of an
            // amount, the solidus of a date, the currency sign — is set INSIDE the word a page
            // writes a number as, so a mark of such a word that the ink named one of them is
            // that mark. What the rule below is about is the BAR, which no word is set with:
            // reading the sign of an amount as the letter its ink is also shaped like reports a
            // character the page never drew.
            if a_number && NUMBER_MARKS.contains(&named[at].0) {
                continue;
            }
            // A mark inside a word is a letter or a figure, so the reading is taken off the
            // best of those the mark's ink could be. Where that is a character of its own
            // rather than one of the stems, it IS the character: nothing about the
            // neighbours says otherwise. Where it is a stem, the shape's own reading stands
            // for the neighbours to settle below, since what the shape said about which
            // stem — a tail on the l, a serif on the I, neither on the bar — is what the
            // position is read against.
            let Some(letter) = letters[at] else {
                continue;
            };
            if !glyphs::STEMS.contains(&letter) {
                named[at].0 = letter;
                continue;
            }
            // What stands NEAREST it, either side, skipping the stems whose own reading is
            // just as open as this one's: the closer a character is, the more it says about
            // which of the four this one is.
            let nearest = |mut over: Box<dyn Iterator<Item = usize>>| -> Option<char> {
                over.find(|other| !open[*other]).map(|other| named[other].0)
            };
            let before = nearest(Box::new((word.start..at).rev()));
            let after = nearest(Box::new(at + 1..word.end));
            let beside: Vec<char> = before.into_iter().chain(after).collect();
            let any = |which: fn(&char) -> bool| beside.iter().any(which);
            named[at].0 = if any(|ch| ch.is_ascii_digit()) {
                '1'
            } else if any(|ch| ch.is_lowercase()) {
                // Among small letters the mark is a letter, and WHICH of the two letter stems
                // it is, is the POSITION's to say: a capital stands where a word of small
                // letters BEGINS and nowhere else in it — a letter standing between two small
                // letters is the small one, whatever the ink made of the serif, the tail or the
                // foot a face draws on either of them. The shape's own opinion is an opinion
                // about the FACE the bank holds, not about the page: the mark is a bare stem,
                // and that it agreed with some face's capital i and not with that face's small
                // l says only that the face cuts its l with a foot the page's face does not —
                // which is no reason to spell a word of small letters with a capital inside it.
                //
                // Where the mark BEGINS the word, the two readings stand on the same footing —
                // the capital that begins a word and the small letter that begins one are both
                // ordinary — so there the shape's opinion is what there is to go on, and a
                // capital is what a mark whose ink did not separate the two is read as
                // ([`glyphs::StemSet`]).
                match named[at].0 {
                    _ if at != word.start => 'l',
                    letter @ ('I' | 'l') if !undecided[at] => letter,
                    _ => 'I',
                }
            } else if any(|ch| ch.is_uppercase()) {
                'I'
            } else {
                named[at].0
            };
        }
    }
    named
}

/// Whether the line's `step`-th named mark was read as a FIGURE.
fn is_figure(named: &[(char, f32)], step: usize) -> bool {
    named
        .get(step)
        .is_some_and(|(ch, _)| ch.is_ascii_digit())
}

/// Whether the line sets its `step`-th named mark on the advance it sets its FIGURES on.
///
/// A face sets every figure on one advance, so a mark the line sets on that advance leaves the
/// empty part of its own cell beside it whatever it inks inside it. Which marks those are is
/// what the mark was read as — a figure — and also WHERE it stands: a mark between two figures
/// of one number stands in a cell of that number, so it is set on the same advance as the
/// figures either side of it even where the ink named it something else. Without that second
/// case a narrow figure the recogniser named a letter leaves the gap of its own empty cell
/// beside it with nothing to measure that gap against, and the number it stands in is read as
/// two words.
fn set_on_figure_advance(
    named: &[(char, f32)],
    separated: &[(usize, Separation)],
    step: usize,
) -> bool {
    if is_figure(named, step) {
        return true;
    }
    let joined_to_the_one_before = separated
        .get(step)
        .is_some_and(|(_, separation)| *separation == Separation::None);
    joined_to_the_one_before
        && step > 0
        && is_figure(named, step - 1)
        && is_figure(named, step + 1)
}

/// The advance this line sets its FIGURES on, in pixels, or `None` for a line that sets no
/// two figures side by side.
///
/// The median step from one figure to the next over the pairs of neighbouring figures the
/// line's own gaps do not separate: those are figures of ONE number, so their step is the
/// advance the face sets every figure on, whatever each of them inks inside it.
///
/// A line whose every pair of figures its gaps DO separate still sets them on that advance —
/// a number of nothing but narrow figures leaves a gap like a space's at every one of its
/// own steps — and there the smallest step two of its figures stand apart by is the estimate,
/// since no two figures of one face stand closer together than its advance.
fn figure_advance(
    marks: &[Settled],
    separated: &[(usize, Separation)],
    named: &[(char, f32)],
) -> Option<f32> {
    let step_between = |step: usize| {
        let before = marks[separated[step - 1].0].glyph;
        let after = marks[separated[step].0].glyph;
        after.glyph_step_from(&before)
    };
    let figures: Vec<usize> = (1..separated.len())
        .filter(|step| is_figure(named, *step) && is_figure(named, step - 1))
        .collect();
    let together: Vec<f32> = figures
        .iter()
        .filter(|step| separated[**step].1 == Separation::None)
        .map(|step| step_between(*step))
        .collect();
    median_of(&together).or_else(|| {
        figures
            .iter()
            .map(|step| step_between(*step))
            .reduce(f32::min)
    })
}

/// How one line's named marks fall into WORDS: the separator rule the line's own marks set,
/// what separates each named mark from the one before it, and the character each was read
/// as.
///
/// [`Separated::marks`] and [`Separated::named`] are index-aligned, and both hold one entry
/// per NAMED mark of the line in reading order: a mark that matched no glyph contributes no
/// character and separates nothing.
struct Separated {
    separators: Separators,
    marks: Vec<(usize, Separation)>,
    named: Vec<(char, f32)>,
}

/// Separate one line's `marks` into its words, measured off THAT line's own marks.
///
/// The ONE place a line's word and column breaks are decided, so the text, the measured
/// words and the reading of its bare stems cannot disagree about where its words are.
///
/// Two marks are separated by what they stand apart PAST the gap the characters they were
/// named as leave when a proportional face sets them side by side ([`spacing::Letterforms`]),
/// which is what a word space measures; a pair with no letterforms to measure against, and a
/// line set in one CELL per character, are separated by the line's own gaps and steps
/// ([`Separators`]).
fn separate(marks: &[Settled], line: glyphs::Line) -> Separated {
    let boxes: Vec<GlyphBox> = marks.iter().map(|mark| mark.glyph).collect();
    let median_width = median(boxes.iter().map(GlyphBox::width)).unwrap_or(1.0);
    let gaps: Vec<usize> = boxes
        .windows(2)
        .map(|pair| pair[1].x0.saturating_sub(pair[0].x1 + 1))
        .collect();
    // The STEP from each mark to the next: the pitch the line's characters are set at,
    // which is what its word and column separators are measured against.
    let steps: Vec<usize> = boxes
        .windows(2)
        .map(|pair| pair[1].x0.saturating_sub(pair[0].x0))
        .collect();
    // Which marks a line separates into words, and which into COLUMNS, is a property of
    // THIS line's own marks: see [`Separators`].
    let separators = Separators::of(&boxes, &gaps, &steps, median_width);
    // What the characters this line's marks were named as leave between them, which is what
    // its gaps are measured against where it sets each of them in its own width.
    let letterforms = match separators {
        Separators::Monospaced { .. } => None,
        Separators::Proportional { .. } => spacing::Letterforms::of(marks, line),
    };
    let separated_with = |shown: bool| -> Vec<(usize, Separation)> {
        let mut separated: Vec<(usize, Separation)> = Vec::new();
        let mut previous: Option<(&GlyphBox, char)> = None;
        for (at, mark) in marks.iter().enumerate() {
            let Some(named) = mark.named else {
                continue;
            };
            let separation = match previous {
                None => Separation::Word,
                Some((before, before_ch)) => match separators.between(before, &mark.glyph) {
                    // A gap of several character pitches is the boundary of two COLUMNS
                    // whatever the letterforms either side of it leave, which no space covers.
                    Separation::Column => Separation::Column,
                    // Where the line's OWN GAPS fell into a cluster of bearings and a cluster of
                    // spaces, and this gap stands in the second of them, the line itself has
                    // shown a space here — measured on the page as it was rendered, halo and all
                    // — and what the letterforms are then asked for is only that the gap stand
                    // as wide as the two of them leave ([`spacing::Letterforms::between`]).
                    measured => letterforms
                        .and_then(|set| {
                            set.between(
                                before,
                                before_ch,
                                &mark.glyph,
                                named.letterform(),
                                separators
                                    .clustered_word_gap()
                                    .filter(|_| shown && measured == Separation::Word),
                            )
                        })
                        .unwrap_or(measured),
                },
            };
            separated.push((at, separation));
            previous = Some((&mark.glyph, named.letterform()));
        }
        separated
    };
    // The letterforms' own reading of the line first. A line they read as ONE WORD holds one
    // word: a space is set on an advance that covers a good part of a character's pitch, so a
    // line that really sets one shows at least one gap standing clear of the letterforms either
    // side of it by that much. Only where such a gap stands does the line hold more than one
    // word — and only then is the boundary its own gaps cluster at the evidence of a space that
    // [`spacing::Letterforms::between`] takes it for, since a line of one word clusters its own
    // BEARINGS into exactly such a boundary whenever the page's rendering widened some of them
    // and closed others.
    let separated = separated_with(false);
    let mut separated = if separated
        .iter()
        .skip(1)
        .any(|(_, separation)| *separation == Separation::Word)
    {
        separated_with(true)
    } else {
        separated
    };
    let named = settle_stems(marks, &separated);
    // A face sets its FIGURES on one advance, so the gap a narrow figure leaves inside its
    // own cell is as wide as a space's: where the line shows that advance, a mark that
    // FOLLOWS a figure is separated by what its step covers past that advance as well as by
    // the gap the figure's empty cell left (see [`Separators::between_set_on`]). It is the
    // LEFT mark that has to be set on that advance ([`set_on_figure_advance`]), since what the
    // step covers is the advance of the mark it starts from — which is why the point of an
    // amount stays part of it.
    //
    // The LESSER of the two separations, because each of them measures one space and each
    // carries what the other cannot see: the gap carries the empty part of a narrow figure's
    // own cell, which is as wide as a space, while the step past the advance carries the
    // LEFT BEARING of whatever follows the figure, which a proportional face sets in the
    // width of that mark's own ink — a flat capital leaves a bearing where a round figure
    // overshoots its own, and a quarter of a pitch between the two is an ordinary pair of
    // letterforms rather than a space. So a space stands between them where BOTH measures
    // show one and not where either alone does. The stems are then read again, since what a
    // bare stem is depends on the word it stands in.
    let named = match figure_advance(marks, &separated, &named) {
        None => named,
        Some(advance) => {
            for step in 1..separated.len() {
                if !set_on_figure_advance(&named, &separated, step - 1) {
                    continue;
                }
                let before = marks[separated[step - 1].0].glyph;
                let after = marks[separated[step].0].glyph;
                separated[step].1 = separated[step]
                    .1
                    .min(separators.between_set_on(&before, &after, advance));
            }
            settle_stems(marks, &separated)
        }
    };
    Separated {
        separators,
        marks: separated,
        named,
    }
}

impl Separated {
    /// The words this line was separated into, in reading order: a word is a run of named
    /// marks nothing separates.
    #[cfg(test)]
    fn words(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (step, (_, separation)) in self.marks.iter().enumerate() {
            let ch = self.named[step].0;
            match out.last_mut() {
                Some(word) if *separation == Separation::None => word.push(ch),
                _ => out.push(String::from(ch)),
            }
        }
        out
    }
}

impl InkLine {
    /// How many CELLS the rules `crossing` this line separate the mark ending at column
    /// `before` from the mark starting at column `after` by.
    ///
    /// A ruling line drawn between two marks of a row is the boundary of the cells they
    /// stand in, whatever the gap between them measures, and two rules with no mark between
    /// them bound a cell nothing was drawn in — so the count is the number of rules crossed
    /// rather than whether any was.
    ///
    /// `crossing` is in column order, so the rules standing in one gap are a RUN of it: the
    /// run is found by a search and walked only as far as the gap reaches. Reading a line
    /// therefore costs its own marks and the rules that really stand between them rather than
    /// the product of the two counts.
    ///
    /// A cell at either END of a row is bounded by one rule and the table's own border
    /// rather than by two marks, so the ends are counted on their own
    /// ([`Self::outside`]).
    fn divided(crossing: &[&Rule], before: usize, after: usize) -> usize {
        let from = crossing.partition_point(|rule| rule.left() <= before);
        crossing
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|rule| rule.left() < after)
            .filter(|rule| rule.divides(before, after))
            .count()
    }

    /// How many CELLS of a ruled row stand OUTSIDE its marks on one side: the rules standing
    /// clear of them, less the outermost, which is the table's own border.
    ///
    /// A row whose first or last cell was left empty is bounded there by a rule and that
    /// border rather than by two marks, so counting only the rules BETWEEN two marks would
    /// report one cell too few and shift every `ColumnIndex` after it. `beyond` says which
    /// side is meant: the rules that end before the row's first mark, or the ones that begin
    /// after its last.
    fn outside(crossing: &[&Rule], beyond: impl Fn(&Rule) -> bool) -> usize {
        crossing
            .iter()
            .filter(|rule| beyond(rule))
            .count()
            .saturating_sub(1)
    }

    /// Recognise this line: its characters, and the word and column breaks between them.
    /// `Ok(None)` when nothing in the line matched a glyph, so the line carries no text.
    ///
    /// `ruled` are the rules drawn on the page, which delimit this line's cells.
    fn render(
        &self,
        ink: &Ink,
        ruled: &[Rule],
        budget: &Budget,
    ) -> Result<Option<RenderedLine>, Unreadable> {
        // The rules that cross THIS line, in column order: taken once for the line rather
        // than once per mark of it.
        let crossing: Vec<&Rule> = ruled
            .iter()
            .filter(|rule| rule.crosses(self.top, self.bottom))
            .collect();
        // Where this line sets its characters, which is the frame each of its marks is
        // measured and named in.
        let line = glyphs::line_of(&self.glyphs, self.top, self.bottom);
        // What its marks ARE: a run of inked columns is one mark only until the naming
        // says otherwise (see [`settle`]).
        let mut marks = settle(ink, self, line, budget)?;
        // And what they are in the face the line is SET IN, which is what settles a mark some
        // other face of the bank fits by a hair (see [`settle_faces`]).
        settle_faces(ink, &mut marks, line);
        // And what a bare stem of a line whose rendering KEPT the dots of its letters is: not
        // one of them (see [`settle_dots`]).
        settle_dots(ink, &mut marks, line);
        // Where this line's words are, and what each of its marks was read as.
        let Separated {
            separators,
            marks: separated,
            named,
        } = separate(&marks, line);
        // The character cell the line's left margin is reported in, so a line that
        // starts half way across the page is laid out half way across its text.
        let cell = separators.cell();

        let mut text = String::new();
        let mut score_total = 0.0f32;
        let mut score_count = 0usize;
        let mut words: Vec<WordRun> = Vec::new();

        for (step, (at, separation)) in separated.iter().enumerate() {
            let glyph = &marks[*at].glyph;
            let (ch, score) = named[step];
            // Whether this glyph starts a new word is decided by the same gaps the text
            // is separated on, so the measured words and the words of the text are one
            // and the same list.
            let starts_word = if step == 0 {
                let indent = ((glyph.x0 as f32 / cell).round() as usize).min(MAX_INDENT);
                text.push_str(&" ".repeat(indent));
                // The cells the row's ruling lines bound to the LEFT of its first mark, each
                // one a cell nothing was drawn in.
                let leading = Self::outside(&crossing, |rule| rule.right() < glyph.x0);
                for _ in 0..leading.min(MAX_INDENT) {
                    text.push('\t');
                }
                true
            } else {
                // A rule drawn down the page between this mark and the one before it is the
                // boundary of two CELLS of a ruled row, so it separates them into columns
                // whatever their own gap measures.
                let before = &marks[separated[step - 1].0].glyph;
                match Self::divided(&crossing, before.x1, glyph.x0) {
                    0 => match separation {
                        Separation::Column => {
                            text.push('\t');
                            true
                        }
                        Separation::Word => {
                            text.push(' ');
                            true
                        }
                        Separation::None => false,
                    },
                    crossed => {
                        for _ in 0..crossed.min(MAX_INDENT) {
                            text.push('\t');
                        }
                        true
                    }
                }
            };
            text.push(ch);
            let named_ink = (score - glyphs::MIN_MATCH) * marks[*at].ink;
            match words.last_mut() {
                Some(word) if !starts_word => word.extend(glyph, score, named_ink),
                _ => words.push(WordRun::starting_at(glyph, score, named_ink)),
            }
            score_total += score;
            score_count += 1;
        }
        if score_count == 0 {
            return Ok(None);
        }
        // The cells the row's ruling lines bound to the RIGHT of its last mark, counted the
        // same way as the ones to the left of its first.
        if let Some(last) = separated.last().map(|(at, _)| marks[*at].glyph) {
            let trailing = Self::outside(&crossing, |rule| rule.left() > last.x1);
            for _ in 0..trailing.min(MAX_INDENT) {
                text.push('\t');
            }
        }
        Ok(Some(RenderedLine {
            text,
            score_total,
            score_count,
            // Only the ink of a WORD of several characters counts towards how well the page
            // was read: see [`PageRead::strength`].
            named_ink: words
                .iter()
                .filter(|word| word.score_count >= MIN_WORD_CHARACTERS)
                .map(|word| word.named_ink)
                .sum(),
            // Every word of it counts towards whether the frame's ink is the ink of characters
            // at all: see [`PageRead::read_share`].
            read_ink: words.iter().map(|word| word.named_ink).sum(),
            words,
        }))
    }
}

/// Reading a page whose letters were set so tight that their ink runs together.
#[cfg(test)]
#[path = "ocr/zzz_tmp_probe.rs"]
mod letters_set_tight;

#[cfg(test)]
mod probe;

/// Reading a page whose lines are set in NOTHING BUT SMALL LETTERS, so the capital height its
/// frames are scaled by was measured off its own ascenders.
#[cfg(test)]
#[path = "ocr/zzz_ell_probe.rs"]
mod lines_of_small_letters;

/// Reading a page drawn small and enlarged to be legible.
#[cfg(test)]
mod upscaled;

/// Reading the label/value lines of a receipt off an enlarged page.
#[cfg(test)]
mod receipts;

/// Reading a page set at the SMALL rasters a document's text is set at and enlarged.
#[cfg(test)]
mod small_rasters;

/// Reading the NUMBERS such a page sets: figures, and the marks a number is written with.
#[cfg(test)]
#[path = "ocr/zzz_small_probe.rs"]
mod numbers_of_a_small_raster;

/// Every character of a token alphabet, read off a page set in a pixel face and enlarged.
#[cfg(test)]
mod token_alphabet;

/// The pages those tests, and [`glyphs`]', draw for the recogniser to read.
#[cfg(test)]
mod test_pages;

/// Reading a line set small on a WIDE SHEET in a face the bank holds no cut of, enlarged.
#[cfg(test)]
#[path = "ocr/wide_sheet_probe.rs"]
mod enlarged_wide_sheets;

/// The ink one piece of a cut run is named from: the stroke the cut severed.
#[cfg(test)]
#[path = "ocr/trial.rs"]
mod severed_strokes;

/// Reading the characters of a token off a page set in a proportional face.
#[cfg(test)]
#[path = "ocr/diag.rs"]
mod tokens;

/// How a line that sets its characters on one advance is separated into words.
#[cfg(test)]
#[path = "ocr/scratch.rs"]
mod figures;

/// Telling a figure from the letter a face cuts from the same letterform.
#[cfg(test)]
#[path = "ocr/sweep.rs"]
mod letterforms;

/// Reading a page whose strokes kept their anti-aliased edge.
#[cfg(test)]
#[path = "ocr/zdiag.rs"]
mod spread_ink;

/// Where a line of a page drawn small and enlarged separates its words.
#[cfg(test)]
#[path = "ocr/zzscratch.rs"]
mod separated_words;

/// The same for a page set in a face the recogniser holds no template of.
#[cfg(test)]
#[path = "ocr/zzsweep.rs"]
mod separated_words_of_another_face;

/// The characters of a word drawn in ONE-STROKE LETTERFORMS, off the recogniser itself.
///
/// TODO: this file belongs at `src/state/ocr/one_stroke_letterforms.rs`, which is the module it
/// is declared as; it is reached through a `#[path]` override only because the tooling that
/// added it could create a file but not rename one. Rename it and drop the override on the next
/// touch of this module.
#[cfg(test)]
#[path = "ocr/zzcedar.rs"]
mod one_stroke_letterforms;

/// The same over a page set in a PIXEL face.
///
/// TODO: this file belongs at `src/state/ocr/one_stroke_letterforms_of_a_pixel_face.rs`; see
/// the note on [`one_stroke_letterforms`].
#[cfg(test)]
#[path = "ocr/zzcedar2.rs"]
mod one_stroke_letterforms_of_a_pixel_face;

/// The same over a page drawn SMALL on a wide sheet and submitted as it stands.
///
/// TODO: this file belongs at `src/state/ocr/one_stroke_letterforms_of_a_small_page.rs`; see
/// the note on [`one_stroke_letterforms`].
#[cfg(test)]
#[path = "ocr/zzcedar3.rs"]
mod one_stroke_letterforms_of_a_small_page;

/// Reading a page whose own rendering ran two of a character's strokes together.
///
/// TODO: this file belongs at `src/state/ocr/merged_strokes.rs`; see the note in it.
#[cfg(test)]
#[path = "ocr/zzprobe9.rs"]
mod merged_strokes;

/// Reading a page set small and enlarged by REPEATING its pixels, with nothing smoothed.
///
/// TODO: this file belongs at `src/state/ocr/enlarged_without_smoothing.rs`; see the note in it.
#[cfg(test)]
#[path = "ocr/zzbowlsweep.rs"]
mod enlarged_without_smoothing;

/// Reading a page whose own rendering dropped one row of a stroke.
#[cfg(test)]
mod dropped_strokes;

/// Reading a page of letters a face draws as a stem and ONE STROKE MORE, drawn small and enlarged.
#[cfg(test)]
mod crossbarred_stems;

/// Reading two letters the page set so tight that one's CROSSBAR runs into the other.
#[cfg(test)]
mod touching_crossbars;

/// Reading a character a face draws as another character and ONE STROKE MORE.
#[cfg(test)]
mod strokes_apart;

/// Reading a page a renderer handed over as a PAGE: lines set LARGE on a sheet of its own.
///
/// TODO: this file belongs at `src/state/ocr/large_pages.rs`; see the note in it.
#[cfg(test)]
#[path = "ocr/zz_sheet_probe.rs"]
mod large_pages;

/// How many PAGES a submitted raster container states.
///
/// TODO: this file belongs at `src/state/ocr/container_pages.rs`; see the note in it.
#[cfg(test)]
#[path = "ocr/zz_large_probe.rs"]
mod container_pages;

/// Reading a page set in a SERIF face, which is what most printed documents are set in.
#[cfg(test)]
mod serif_pages;

/// Reading the letterforms a face draws around a BOWL, which a comparison of two grids tells
/// apart worst.
///
/// TODO: this file belongs at `src/state/ocr/round_letterforms.rs`; see the note in it.
#[cfg(test)]
#[path = "ocr/zzz_sweep_probe.rs"]
mod round_letterforms;

/// The same at either end of the range a document's own text is set at.
#[cfg(test)]
#[path = "ocr/zzz_word_probe.rs"]
mod serif_pages_at_every_size;

/// Reading a frame that carries NO TEXT: a picture, whose ink is no character's; and a page
/// that carries both a picture and text.
#[cfg(test)]
mod pictures;

#[cfg(test)]
#[path = "ocr/zz_blob_probe.rs"]
mod pictures_beside_text;

#[cfg(test)]
#[path = "ocr/zzz_pair_probe.rs"]
mod adjacent_glyph_pairs;

#[cfg(test)]
mod tests;

/// How one line's marks are separated into its words and its columns, and the order statistics
/// the rest of the reading takes.
mod separators;
pub(crate) use separators::*;
