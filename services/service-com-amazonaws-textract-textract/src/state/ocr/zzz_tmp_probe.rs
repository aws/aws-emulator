// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose letters' ink RUNS TOGETHER, off the recogniser itself: where such a run
//! of ink divides into the characters the page drew, and where such a line divides into words.
//!
//! A page drawn a dozen pixels to the line and enlarged to be legible carries every stroke as a
//! ramp pixels wide, so the letters a face set a fraction of a pixel apart arrive TOUCHING: a
//! whole word of them comes out as one run of inked columns, and every gap of the line — the
//! bearings inside its words and the spaces between them alike — is measured narrower than it
//! was set by the halo the ink spread either side of itself.
//!
//! THE RULES UNDER TEST, both of them about such a page:
//!
//! 1. A run of ink divides into its characters where their FACING SIDES meet, and never down the
//!    inside of one of them: a counter is ground a character's own strokes close AROUND — the
//!    bowl of a `D`, the ring of an `O` — so a column that crosses one divides that character
//!    rather than two, however deeply the run's ink narrows there. It is exactly the wrong place
//!    that tempts a reading, because the counters of a word of round letters are the DEEPEST
//!    narrowings its ink has, while the place two of them really divide carries the most ink of
//!    any column between them.
//! 2. Where a line's own gaps fall into a cluster of bearings and a cluster of spaces, and that
//!    boundary stands at a good part of what a space's own advance covers, the line has shown a
//!    space at every gap above it: the halo takes the same width off every gap of the line, which
//!    leaves its spaces and its bearings as far apart as they were drawn while taking each of
//!    them below the gap the bearings of a face ([`super::spacing`]) account for. What those
//!    letterforms are then asked for is that the gap stand as wide as the two of them leave,
//!    which is the evidence the two measures have in common.
//!
//! The rows of the first rule are laid out as PIXELS rather than drawn by a rasteriser, and the
//! rows of the second as the MARKS of a line, so what is under test is the rule itself rather
//! than a rasteriser: which columns of a run of ink are the inside of one of its characters, and
//! where a line of named marks divides into words. The first differ along what that rule
//! generalises over — the letterforms set together, which of them closes a counter of its own,
//! and whether the ground between two of them is closed by the pair rather than by either one —
//! and the second along how many words the line holds, how wide its own bearings stand against
//! its spaces, and whether a FIGURE stands beside the gap. Beside both, pages DRAWN in both
//! families of the recogniser's bank and set tight enough that their letters touch, differing
//! along the face, the size the page was set at and the words each line carries.
//!
//! TODO: this file belongs at `src/state/ocr/letters_set_tight.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added
//! it could create a file but not rename one. Rename it and drop the override on the next touch
//! of this module.

use super::test_pages::tracked_outline_sheet;
use super::*;

/// How many rows the pixel pages below stand: a capital height a page is legibly drawn at.
const ROWS: usize = 16;

/// The page `rows` lays out: `#` for a pixel of a stroke and anything else for the ground.
fn page(rows: &[&str]) -> Ink {
    let width = rows.iter().map(|row| row.len()).max().unwrap_or(0);
    let mut gray =
        image::GrayImage::from_pixel(width as u32, rows.len() as u32, image::Luma([255]));
    for (y, row) in rows.iter().enumerate() {
        for (x, cell) in row.chars().enumerate() {
            if cell == '#' {
                gray.put_pixel(x as u32, y as u32, image::Luma([0]));
            }
        }
    }
    Ink::within(&gray, None)
}

/// The band of rows that page's one line of ink stands in.
fn band(ink: &Ink) -> InkLine {
    let glyphs = ink.glyphs_between(0, ROWS - 1);
    InkLine {
        top: 0,
        bottom: ROWS - 1,
        glyphs,
    }
}

/// Two round letters set so tight their sides touch: each closes a counter of its own, and the
/// column where they meet closes nothing.
const TWO_RINGS: &[&str] = &[
    "...##################...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...#.......##.......#...",
    "...##################...",
    "........................",
];

/// A letter whose counter is OPEN set tight against another of the same, their arms meeting
/// above and below: the ground the PAIR encloses between their facing sides reaches into both of
/// them, so it stands wider than it is tall and is no counter of either.
const TWO_OPEN_COUNTERS_FACING: &[&str] = &[
    "...##################...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...#................#...",
    "...##################...",
    "........................",
];

/// One round letter on its own: the whole of its ink is one character, and the only place its
/// ink narrows is the inside of that character.
const ONE_RING: &[&str] = &[
    "...##########...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...#........#...",
    "...##########...",
    "................",
];

/// RULE 1: the columns of a run of ink that cross a COUNTER are the ones inside one of its
/// characters, and the column where two characters' facing sides meet is not one of them — so no
/// cut of the run is offered down the inside of a character, and the place two of them divide is
/// offered whatever its ink measures.
#[test]
fn a_run_is_never_cut_down_the_inside_of_one_of_its_characters() {
    /// One row: the page's ink, the columns a counter of ONE of its characters stands in, the
    /// columns that may be cut, and whether any cut of the run is offered at all.
    struct Row {
        case: &'static str,
        rows: &'static [&'static str],
        counters: &'static [usize],
        clear: &'static [usize],
        cuttable: bool,
    }
    let cases: &[Row] = &[
        Row {
            case: "two rings set touching",
            rows: TWO_RINGS,
            // The ground each ring closes around itself, and nothing of the columns its own
            // sides stand in or of the two sides where the rings meet.
            counters: &[5, 7, 9, 14, 16, 18],
            clear: &[3, 4, 11, 12, 19, 20],
            cuttable: true,
        },
        Row {
            case: "the ground two facing open counters enclose between them",
            rows: TWO_OPEN_COUNTERS_FACING,
            // Ground that reaches into both letters stands wider than it is tall: no counter of
            // either of them, so every column of it may be cut.
            counters: &[],
            clear: &[4, 8, 12, 15, 16, 19],
            cuttable: true,
        },
        Row {
            case: "one ring on its own",
            rows: ONE_RING,
            counters: &[5, 7, 9],
            clear: &[3, 4, 11, 12],
            // Nothing of this run but the inside of its one character could be cut, so it is
            // read as the one mark it is.
            cuttable: false,
        },
    ];
    for row in cases {
        let ink = page(row.rows);
        let band = band(&ink);
        let line = glyphs::line_of(&band.glyphs, band.top, band.bottom);
        let run = *band
            .glyphs
            .first()
            .unwrap_or_else(|| panic!("case {:?}: the page carries a run of ink", row.case));
        let counters = ink.counters_in(&run, &band, line);
        let crossed = |column: usize| counters.get(column - run.x0).copied();
        for column in row.counters {
            assert_eq!(
                crossed(*column),
                Some(true),
                "case {:?}: column {column} crosses a counter of one of the run's characters, \
                 got {counters:?} from column {}",
                row.case,
                run.x0
            );
        }
        for column in row.clear {
            assert_eq!(
                crossed(*column),
                Some(false),
                "case {:?}: column {column} crosses no counter of any one character, got \
                 {counters:?} from column {}",
                row.case,
                run.x0
            );
        }
        // And what the segmentation may cut the run at: never a column inside one of its
        // characters, whatever the run's ink does there.
        let candidates = ink.cut_candidates(&run, &band, line, MAX_CUT_CANDIDATES);
        for at in &candidates {
            assert!(
                !row.counters.contains(at),
                "case {:?}: the cut candidates {candidates:?} must leave out column {at}, which \
                 runs down the inside of one character",
                row.case
            );
        }
        assert_eq!(
            !candidates.is_empty(),
            row.cuttable,
            "case {:?}: whether this run offers a cut at all, got {candidates:?}",
            row.case
        );
    }
}

/// `lines` drawn with the outline face `face` at `size` pixels, each character set on `tracking`
/// of its own advance so the face's letters stand TIGHT, on a sheet sized for a page and enlarged
/// [`LARGER`] times, as the pixels of one page.
///
/// The drawing is [`super::test_pages::tracked_outline_sheet`]'s, with the enlargement's filter
/// set to the `image` crate's Lanczos resampling — what an image editor, a viewer or a browser
/// enlarges a page with: every stroke of the result is a ramp several pixels wide, so the letters
/// a tracking below one sets a fraction of a pixel apart arrive touching.
fn tight_page(lines: &[&str], face: &[u8], size: f32, tracking: f32) -> image::GrayImage {
    tracked_outline_sheet(
        lines,
        face,
        size,
        SHEET,
        LARGER,
        image::imageops::FilterType::Lanczos3,
        tracking,
    )
}

/// The sheet those pages are drawn on, before the enlargement: wide enough for a line of several
/// words at the sizes below, its lines a line's pitch apart.
const SHEET: (usize, usize) = (260, 24);

/// How many times larger such a page is made: enough that a page drawn a dozen pixels to the
/// line is legible, which is why a caller enlarges one at all.
const LARGER: u32 = 6;

/// RULES 1 AND 2 over the service's own recogniser: a page whose letters were set tight enough
/// to touch reads as the characters it was drawn with, separated into the words it was set with.
#[test]
fn a_page_whose_letters_touch_reads_as_the_words_drawn() {
    /// One row: the face, the size the page was set at, how much of its own advance each
    /// character was set on, and the lines it draws.
    struct Row {
        name: &'static str,
        face: &'static [u8],
        size: f32,
        tracking: f32,
        lines: &'static [&'static str],
    }
    let cases: &[Row] = &[
        Row {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 13.0,
            tracking: 0.9,
            lines: &["ODD DOCUMENT", "GOOD BOOK"],
        },
        Row {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 13.0,
            tracking: 0.85,
            lines: &["ROUND BOWL"],
        },
        Row {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 14.0,
            tracking: 0.9,
            lines: &["GOOD BOOK", "ROUND BOWL"],
        },
        Row {
            name: "another sans-serif",
            face: dejavu::sans::regular(),
            size: 14.0,
            tracking: 0.9,
            lines: &["GOOD BOOK", "ODD DOCUMENT"],
        },
        Row {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 13.0,
            tracking: 0.9,
            lines: &["GOOD OLD DOCUMENT"],
        },
        Row {
            name: "the reference face",
            face: ttf_noto_sans::REGULAR,
            size: 14.0,
            tracking: 0.9,
            lines: &["CODE 2B2 DOCUMENT"],
        },
        Row {
            name: "another sans-serif",
            face: dejavu::sans::regular(),
            size: 13.0,
            tracking: 0.9,
            lines: &["ODD DOCUMENT CODE"],
        },
        Row {
            name: "another sans-serif",
            face: dejavu::sans::regular(),
            size: 14.0,
            tracking: 0.9,
            lines: &["DOC 2023 CODE"],
        },
    ];
    for row in cases {
        let case = format!(
            "{:?} in {} at {} pixels, set on {} of its advance and enlarged {LARGER} times",
            row.lines, row.name, row.size, row.tracking
        );
        let page = tight_page(row.lines, row.face, row.size, row.tracking);
        // What makes the case one: the page really does set its letters touching, so its words
        // reach the segmentation as runs of ink holding more than one character each.
        let ink = Ink::within(&page, None);
        let bands = ink
            .text_lines()
            .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
        let widest = bands
            .iter()
            .map(|band| {
                let line = glyphs::line_of(&band.glyphs, band.top, band.bottom);
                band.glyphs
                    .iter()
                    .map(|run| run.width() as f32 / line.cap)
                    .fold(0.0f32, f32::max)
            })
            .fold(0.0f32, f32::max);
        assert!(
            widest > 1.4,
            "case {case}: the letters of such a page run together, so one of its runs of ink \
             holds more than one character; the widest stands {widest} capital heights"
        );
        let read = read_pixels(&page)
            .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
        let found: Vec<String> = read
            .text
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<&str>>().join(" "))
            .collect();
        let drawn: Vec<String> = row.lines.iter().map(|line| (*line).to_owned()).collect();
        assert_eq!(
            found, drawn,
            "case {case}: the characters drawn must be the characters read and the words drawn \
             the words read, got {:?}",
            read.text
        );
    }
}

/// One mark of a line laid out by hand: the character it was named, the gap it leaves after the
/// mark before it and how wide its own ink stands, in the pixels of a line whose capitals are
/// [`CAP`] tall.
struct Mark {
    ch: char,
    gap: usize,
    width: usize,
}

/// The capital height the lines below are laid out at: a page drawn a dozen pixels to the line
/// and enlarged to be legible, which is where a word space leaves a gap of a handful of pixels.
const CAP: usize = 52;

/// The marks `spec` lays out, named as the characters it gives, each standing the full height of
/// its line.
fn marks_of(spec: &[Mark]) -> Vec<Settled> {
    let mut marks: Vec<Settled> = Vec::new();
    let mut at = 0usize;
    for mark in spec {
        at += mark.gap;
        let glyph = GlyphBox {
            x0: at,
            x1: at + mark.width - 1,
            y0: 0,
            y1: CAP - 1,
        };
        at += mark.width;
        marks.push(Settled {
            glyph,
            ink: (mark.width * CAP) as f32,
            named: Some(glyphs::Named {
                ch: mark.ch,
                score: 0.9,
                open: false,
                letter: None,
                stems: glyphs::StemSet::default(),
                alike: glyphs::Alike::default(),
                face: Some(0),
                drawn_apart: false,
                named_apart: false,
            }),
            piece: None,
        });
    }
    marks
}

/// The words the separation reads the line `spec` as.
fn words_of(spec: &[Mark]) -> Vec<String> {
    let marks = marks_of(spec);
    let boxes: Vec<GlyphBox> = marks.iter().map(|mark| mark.glyph).collect();
    separate(&marks, glyphs::line_of(&boxes, 0, CAP - 1)).words()
}

/// RULE 2, over the separation itself: where a line's own gaps fall into a cluster of bearings
/// and a cluster of spaces, and that boundary covers a good part of what a space's advance
/// covers, a gap above it that stands as wide as the two letterforms leave is a SPACE — and
/// where any of that does not hold, the gap is a bearing however wide it stands.
///
/// Laid out as marks rather than drawn, so what is under test is the rule and not a rasteriser:
/// each row gives the character each mark was named, the gap it leaves after the one before it
/// and how wide its own ink stands. The rows differ along what the rule generalises over — how
/// many words the line holds, how wide its own bearings stand against its spaces, whether a
/// FIGURE stands beside the gap, and whether the line holds a space at all.
#[test]
fn a_line_divides_its_words_where_its_own_gaps_show_a_space() {
    /// One row: the line's marks and the words it must be separated into.
    struct Row {
        case: &'static str,
        /// `(character, the gap before it, how wide its ink stands)`.
        line: &'static [(char, usize, usize)],
        words: &'static [&'static str],
    }
    let cases: &[Row] = &[
        Row {
            // The gap before the last word stands barely wider than the two flat-sided
            // letterforms around it leave — what the halo of an enlarged page leaves of a space
            // — while the line's own gaps still fall into its bearings (up to 8) and its spaces
            // (14 and 20), a boundary standing at well over half a space.
            case: "three words, the last space closed to a hair by the halo",
            line: &[
                ('D', 0, 40),
                ('O', 0, 45),
                ('C', 8, 40),
                ('O', 20, 45),
                ('D', 3, 40),
                ('D', 0, 40),
                ('D', 14, 40),
                ('O', 8, 45),
                ('C', 0, 40),
            ],
            words: &["DOC", "ODD", "DOC"],
        },
        Row {
            // A word standing around a NARROW letter, whose bearings leave gaps of their own as
            // wide as a space: nothing on the line shows a space, so the cluster its own
            // bearings fall into is no evidence of one and the word stands whole.
            case: "one word whose own bearings cluster",
            line: &[
                ('R', 0, 30),
                ('E', 0, 31),
                ('C', 9, 40),
                ('E', 0, 31),
                ('I', 9, 14),
                ('P', 9, 30),
                ('T', 0, 38),
            ],
            words: &["RECEIPT"],
        },
        Row {
            // A FIGURE's own cell: a face sets its figures on one advance, so a narrow figure
            // leaves a gap as wide as a space inside that cell. The line's gaps cluster around
            // it exactly as above, and the number still stands as one word.
            case: "a number whose narrow figure leaves its cell empty",
            line: &[
                ('D', 0, 40),
                ('O', 0, 45),
                ('C', 8, 40),
                ('1', 34, 14),
                ('O', 16, 45),
                ('1', 16, 14),
            ],
            words: &["DOC", "1O1"],
        },
        Row {
            // The gap before the last run stands above the step this line's own gaps cluster at,
            // and that step stands well below what a space's advance covers: a boundary like
            // that is the one between two clusters of the line's own BEARINGS, which a page
            // whose halo closed some of a word's gaps and not others leaves, so the gap is a
            // bearing and the run stands inside the word before it.
            case: "a gap above the line's own cluster but below what a space covers",
            line: &[
                ('D', 0, 40),
                ('O', 0, 45),
                ('C', 0, 40),
                ('O', 20, 45),
                ('D', 0, 40),
                ('D', 0, 40),
                ('D', 12, 40),
                ('O', 0, 45),
                ('C', 0, 40),
            ],
            words: &["DOC", "ODDDOC"],
        },
    ];
    for row in cases {
        let spec: Vec<Mark> = row
            .line
            .iter()
            .map(|(ch, gap, width)| Mark {
                ch: *ch,
                gap: *gap,
                width: *width,
            })
            .collect();
        let words = words_of(&spec);
        assert_eq!(
            words,
            row.words.iter().map(|word| (*word).to_string()).collect::<Vec<String>>(),
            "case {:?}: the line {:?} must be separated into {:?}, got {words:?}",
            row.case,
            row.line,
            row.words
        );
    }
}
