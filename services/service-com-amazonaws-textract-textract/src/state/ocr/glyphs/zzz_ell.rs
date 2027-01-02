// SPDX-License-Identifier: CC0-1.0

//! The same rule as [`super::marks_drawn_clear_of_a_stem`]'s, the OTHER WAY ABOUT: ink that
//! really does fall into two marks IS the character a face draws in two.
//!
//! What it pins is that reading a bare stem as a bare stem takes nothing away from a page that
//! drew the dot: the rows are the same rows — the same faces, the same sizes and the same
//! capital heights a line of nothing but small letters measures — with the mark drawn as the
//! dotted letter rather than as the bare one.
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/ink_drawn_in_two_marks.rs`, which is the
//! module it is declared as; it is reached through a `#[path]` override only because the tooling
//! that added it could create a file but not rename one. Rename it and drop the override on the
//! next touch of this module.

use super::marks_drawn_clear_of_a_stem::{faces, mark_of, DOTTED, MEASURED_CAPS, SIZES};
use super::*;

/// RULE: ink that falls into two marks — a dot standing clear of the stem below it — is named
/// the character that face draws in two, whatever capital height its line measured, and reports
/// the mark of its own it carries so its line can settle the bare stems beside it.
#[test]
fn ink_drawn_in_two_marks_is_named_the_character_drawn_in_two() {
    let mut wrong: Vec<String> = Vec::new();
    for (case, face) in faces() {
        for size in SIZES {
            for measured in MEASURED_CAPS {
                let Some(mark) = mark_of(face, *size, 'i', *measured) else {
                    continue;
                };
                // The page that drew this ink drew a dot clear of its stem, so the ink falls
                // into two marks and the rule this is the converse of does not reach it at all.
                if mark.shape.strokes < 2 {
                    continue;
                }
                let named = name_mark(&mark);
                let row = format!(
                    "case {case:?} at {size} pixels, capital height {measured} of the ascender"
                );
                match named {
                    Some(named) if named.ch == 'i' => {
                        if !named.drawn_apart {
                            wrong.push(format!(
                                "{row}: a dot above a stem read as {DOTTED:?} must report the \
                                 mark of its own it carries, reported none"
                            ));
                        }
                    }
                    found => wrong.push(format!(
                        "{row}: a dot above a stem must be named 'i', got {:?}",
                        found.map(|named| named.ch)
                    )),
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "every dotted stem must be read as the dotted letter, these were not: {wrong:#?}"
    );
}
