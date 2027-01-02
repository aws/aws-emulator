// SPDX-License-Identifier: CC0-1.0

//! How long a refusal of this service may be, and what gives when a value the REQUEST
//! carried does not fit.
//!
//! Every modelled refusal of this model whose `message` member targets `NonBlankString` —
//! `AccessDeniedException`, `ResourceNotFoundException`, `ThrottlingException` and
//! `InternalServerException` (`smithy_query(query="shape", shape="NonBlankString")`) —
//! carries at most [`MAX_CHARS`] characters, because that is the `@length` maximum the
//! member's own schema declares. A response member outside the constraint its own schema
//! declares is not a response this service may write, so the bound holds for every sentence
//! it words, whatever the request carried.
//!
//! The sentences that can reach past it are the ones worded AROUND a value of the request:
//! the identifier members a request names a registry or a record with (`RegistryIdentifier`
//! and `RecordIdentifier`, both `@length(min: 1, max: 2048)`) are bounded as widely as the
//! member the sentence travels on, so one of them quoted WHOLE leaves no room for the
//! sentence around it.
//!
//! What gives is the quoted value and never the wording: a refusal's own fixed text states
//! the class of the failure and the rule behind it, so [`echoes_held_to_the_maximum`] hands
//! the values of the request what that text leaves — each its share of the room, and each
//! still reporting how much was sent — and [`held_to_the_maximum`] holds the assembled
//! sentence to the member's maximum whoever assembled it.

/// The greatest number of characters a `message` member of this model admits: the
/// `@length(min: 1, max: 2048)` of `NonBlankString`, the shape every such member of this
/// model targets.
pub const MAX_CHARS: usize = 2048;

/// Each value the REQUEST carried in ONE refusal, held to its share of what that refusal's
/// own fixed text leaves inside [`MAX_CHARS`] — `prose` being the length of that fixed text,
/// the sentence with its quoted values taken out.
///
/// The values come back in the order they were handed in, one per entry, so a caller states
/// each where it stated the value itself. The division is
/// [`::service_common::validation::echoes_held_within`], the shared answer to quoting more
/// than one value inside one bounded member: the room goes to the shortest value first, so a
/// value needing less than an equal share leaves the rest to the ones that state more, and a
/// held value keeps a count of how much was sent — the one thing the caller can read nowhere
/// else.
pub fn echoes_held_to_the_maximum(prose: usize, echoes: &[&str]) -> Vec<String> {
    ::service_common::validation::echoes_held_within(MAX_CHARS, prose, echoes)
}

/// `message` stated in at most [`MAX_CHARS`] characters: the sentence itself when it already
/// fits, and its first [`MAX_CHARS`] characters otherwise.
///
/// The guard every refusal worded around a value of the request passes through after its
/// values were held ([`echoes_held_to_the_maximum`]), so the bound is a property of the
/// answer rather than of an argument about each sentence.
///
/// A `@length` measures a string in CHARACTERS, so the count and the cut are taken in
/// characters: cutting at [`MAX_CHARS`] BYTES would drop the tail of a sentence quoting
/// anything outside ASCII, and a character count can only be smaller than a byte count.
#[must_use]
pub fn held_to_the_maximum(message: String) -> String {
    match message.char_indices().nth(MAX_CHARS) {
        Some((end, _)) => message[..end].to_string(),
        None => message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a sentence is stated in at most [`MAX_CHARS`] characters, and one that already
    /// fits is stated unchanged.
    ///
    /// The rows span what the rule generalises over: the length (far inside the maximum, one
    /// character inside it, exactly on it, one past it and far past it) and the width of the
    /// characters counted, since a `@length` counts characters and not bytes.
    #[test]
    fn a_sentence_is_stated_within_the_members_maximum() {
        // (case, the sentence as worded, whether it is stated unchanged)
        let rows: Vec<(String, String, bool)> = vec![
            ("a short sentence".to_string(), "Registry not found: abc123def456".to_string(), true),
            (
                "one character inside the maximum".to_string(),
                "a".repeat(MAX_CHARS - 1),
                true,
            ),
            ("exactly the maximum".to_string(), "a".repeat(MAX_CHARS), true),
            (
                "one character past the maximum".to_string(),
                "a".repeat(MAX_CHARS + 1),
                false,
            ),
            (
                "far past the maximum".to_string(),
                "b".repeat(4 * MAX_CHARS),
                false,
            ),
            (
                // Characters of three bytes each: the count is of characters, so a sentence
                // of MAX_CHARS of them is inside the maximum however wide they encode.
                "multi-byte characters filling the maximum".to_string(),
                "本".repeat(MAX_CHARS),
                true,
            ),
            (
                "multi-byte characters past the maximum".to_string(),
                "本".repeat(MAX_CHARS + 7),
                false,
            ),
        ];

        for (case, worded, unchanged) in rows {
            let stated = held_to_the_maximum(worded.clone());
            let counted = stated.chars().count();
            assert!(
                counted <= MAX_CHARS,
                "case {case:?}: expected at most {MAX_CHARS} characters, got {counted}"
            );
            assert_eq!(
                stated == worded,
                unchanged,
                "case {case:?}: expected the sentence to be stated {}, got {counted} characters \
                 of {}",
                if unchanged { "unchanged" } else { "cut" },
                worded.chars().count()
            );
            assert!(
                worded.starts_with(&stated),
                "case {case:?}: expected a prefix of the sentence, got {stated:?}"
            );
        }
    }

    /// RULE: the values of the request take what the refusal's own fixed text leaves inside
    /// the maximum, so the whole sentence fits the member and the fixed text survives whole.
    ///
    /// The rows span what the rule generalises over: how many values one sentence quotes, and
    /// how long each is — inside its share, exactly at the member's own maximum (which is
    /// what `RegistryIdentifier` admits), and past it.
    #[test]
    fn the_values_of_the_request_take_what_the_fixed_text_leaves() {
        // (case, the values one sentence quotes)
        let rows: Vec<(&str, Vec<String>)> = vec![
            ("one short value", vec!["abc123def456".to_string()]),
            (
                "one value at the identifier's own maximum",
                vec!["a".repeat(MAX_CHARS)],
            ),
            (
                "two values, one short and one at that maximum",
                vec!["abc123def456".to_string(), "b".repeat(MAX_CHARS)],
            ),
            (
                "two values, both at that maximum",
                vec!["c".repeat(MAX_CHARS), "d".repeat(MAX_CHARS)],
            ),
            (
                "three values past their share",
                vec![
                    "e".repeat(MAX_CHARS),
                    "f".repeat(MAX_CHARS),
                    "g".repeat(MAX_CHARS),
                ],
            ),
        ];

        for (case, values) in rows {
            let quoted: Vec<&str> = values.iter().map(String::as_str).collect();
            // The fixed text of the sentence assembled below, its quoted values taken out:
            // the opening, the closing stop and the separator between each pair of values.
            let prose = "Refused: .".len() + 2 * (quoted.len() - 1);
            let held = echoes_held_to_the_maximum(prose, &quoted);
            assert_eq!(
                held.len(),
                quoted.len(),
                "case {case:?}: expected one entry per quoted value, got {held:?}"
            );
            let sentence = format!("Refused: {}.", held.join(", "));
            let counted = sentence.chars().count();
            assert!(
                counted <= MAX_CHARS,
                "case {case:?}: expected the whole sentence within {MAX_CHARS} characters, got \
                 {counted}"
            );
            assert!(
                sentence.starts_with("Refused: "),
                "case {case:?}: expected the fixed text whole, got {sentence:?}"
            );
            for (value, stated) in values.iter().zip(&held) {
                assert!(
                    value.starts_with(stated.split("... [").next().unwrap_or(stated)),
                    "case {case:?}: expected what is stated to be the value or a prefix of it, \
                     got {stated:?}"
                );
            }
        }
    }
}
