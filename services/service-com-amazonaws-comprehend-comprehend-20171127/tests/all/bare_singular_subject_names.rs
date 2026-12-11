// SPDX-License-Identifier: CC0-1.0

//! What a bare SINGULAR word opening a clause is read as: the name it is written as.
//!
//! The rule: a capitalised word that opens a clause, that no word class of English
//! claims — not the closed-class lexicon, not the verb lexicon, not its common-noun
//! class, and no derivational suffix — that is not written as a plural and that is not
//! read as that clause's own predicate, is tagged `PROPN`; English puts no bare singular
//! COMMON noun in subject position with no determiner in front of it, however much of
//! the subject's phrase stands behind the word. So `PROPN` and `NOUN` are drawn apart by
//! the word and the position it stands in, and never by how the writer happened to
//! capitalise the line: the same word is read `PROPN` opening one line and `NOUN` inside
//! another.
//!
//! The rows span what the rule generalises over: the CASE the line is written in (every
//! word in capitals, title case, sentence case, nothing but lower case), how much of the
//! subject's phrase stands between the word and the predicate (nothing, two further
//! words, no predicate at all), and the three positions the rule leaves alone — a bare
//! plural, a command whose opening word is its own predicate, and the same unknown word
//! standing away from the opening of the line.
//!
//! Asserted through `DetectSyntax` and through `BatchDetectSyntax` over the same rows,
//! because batching changes how many documents one request carries and never how one of
//! them is read.

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::PART_OF_SPEECH_TAG_TYPE_VALUES;

use crate::comprehend_client::Comprehend;
// One reading of a token's tag for every suite that asserts one, and one loop over the
// readings a document must carry.
use crate::token_tags_entity_types_and_key_phrase_spans::{assert_tags, tags_of};

/// `(case, document, the (token, tag) readings the answer must carry)`.
type Row = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// `globex` and `zyntex` are forms no lexicon of this service carries — neither
/// English's own vocabulary nor a name list — so the position each one stands in is the
/// whole of what reads it; `paris` is a city a name lexicon carries, `widgets` is written
/// as an English plural, and `contact` and `report` are forms English's own vocabulary
/// holds.
const ROWS: &[Row] = &[
    (
        // A line that capitalises every one of its words draws no case distinction, so
        // no capital in it is evidence of a name and no run of capitalised words bounds
        // the subject: what reads the opening word is the position alone.
        "a line set in capitals whose subject phrase runs on",
        "GLOBEX QUARTERLY REPORT ARRIVED IN PARIS",
        &[("GLOBEX", "PROPN"), ("ARRIVED", "VERB"), ("PARIS", "PROPN")],
    ),
    (
        "the same words in sentence case",
        "Globex quarterly report arrived in Paris.",
        &[("Globex", "PROPN"), ("arrived", "VERB"), ("Paris", "PROPN")],
    ),
    (
        // The subject is the name alone, with the predicate directly behind it.
        "the name alone in subject position",
        "Zyntex builds the quarry crane.",
        &[("Zyntex", "PROPN"), ("builds", "VERB"), ("crane", "NOUN")],
    ),
    (
        // A title-cased line predicating nothing: a fragment names its topic, and the
        // word opening it is still the name it is written as.
        "a title-cased line that predicates nothing",
        "Globex Quarterly Revenue Report",
        &[("Globex", "PROPN")],
    ),
    (
        // Guard 1: English DOES put a bare plural in subject position, so a plural
        // keeps its common-noun reading there.
        "a bare plural opening the clause",
        "Widgets shipped yesterday.",
        &[("Widgets", "NOUN")],
    ),
    (
        // Guard 2: a command has no subject at all, so its opening word is the
        // predicate it is and not a name.
        "a command whose opening word is its own predicate",
        "Contact John Smith at the office.",
        &[("Contact", "VERB"), ("John", "PROPN"), ("Smith", "PROPN")],
    ),
    (
        // Guard 3: the same unknown word with no capital on it and no opening position
        // to speak for it is the open class it falls to.
        "the same unknown word written in lower case",
        "globex quarterly report arrived in paris",
        &[("globex", "NOUN")],
    ),
    (
        // Guard 3 again, from the other side: the unknown word stands INSIDE a line
        // that capitalises every word, where neither its capital nor its position says
        // anything, so it is read as the open class as well — the same document reads
        // one word of it `PROPN` and this one `NOUN`.
        "an unknown word away from the opening of a line set in capitals",
        "THE REPORT FROM GLOBEX ARRIVED IN PARIS.",
        &[("GLOBEX", "NOUN"), ("REPORT", "NOUN"), ("PARIS", "PROPN")],
    ),
];

/// The invariants every token of an answer carries beside the reading under test: its
/// `Text` is the characters its own offsets delimit, its `Tag` is a value the modelled
/// `PartOfSpeechTagType` names, and its `Score` is a confidence inside (0, 1].
fn assert_tokens_are_spans_of_the_document(case: &str, text: &str, answer: &Value) {
    let characters: Vec<char> = text.chars().collect();
    let tokens = answer["SyntaxTokens"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a SyntaxTokens array, got {answer}"));
    for token in tokens {
        let begin = token["BeginOffset"].as_u64().unwrap_or_default() as usize;
        let end = token["EndOffset"].as_u64().unwrap_or_default() as usize;
        assert!(
            begin < end && end <= characters.len(),
            "case {case:?}: expected a span inside the document, got {begin}..{end} for \
             {token}"
        );
        let slice: String = characters[begin..end].iter().collect();
        assert_eq!(
            token["Text"].as_str(),
            Some(slice.as_str()),
            "case {case:?}: a token's Text is the document between its own offsets \
             {begin}..{end}, got {token}"
        );
        let tag = token["PartOfSpeech"]["Tag"].as_str().unwrap_or_default();
        assert!(
            PART_OF_SPEECH_TAG_TYPE_VALUES.contains(&tag),
            "case {case:?}: {tag:?} is not a modelled PartOfSpeechTagType value, in {token}"
        );
        let score = token["PartOfSpeech"]["Score"].as_f64().unwrap_or(f64::NAN);
        assert!(
            score > 0.0 && score <= 1.0,
            "case {case:?}: expected a Score inside (0, 1], got {score} in {token}"
        );
    }
}

#[tokio::test]
async fn a_bare_singular_subject_is_read_as_the_name_it_is_written_as() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in ROWS {
        let answer = comprehend
            .ok(
                "DetectSyntax",
                &json!({ "Text": text, "LanguageCode": "en" }),
            )
            .await;
        assert_tokens_are_spans_of_the_document(case, text, &answer);
        assert_tags(case, &tags_of(case, &answer), expected);
    }
}

#[tokio::test]
async fn one_batch_reads_every_document_the_same_way() {
    let comprehend = Comprehend::new();
    let text_list: Vec<&str> = ROWS.iter().map(|(_, text, _)| *text).collect();
    let answer = comprehend
        .ok(
            "BatchDetectSyntax",
            &json!({ "TextList": text_list, "LanguageCode": "en" }),
        )
        .await;
    let results = answer["ResultList"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        results.len(),
        ROWS.len(),
        "expected one result per document, got {answer}"
    );
    assert_eq!(
        answer["ErrorList"].as_array().map(Vec::len),
        Some(0),
        "every document of the batch was analysed, so expected an empty ErrorList, got \
         {answer}"
    );
    for (position, ((case, text, expected), result)) in ROWS.iter().zip(&results).enumerate() {
        let case = format!("{case} / batched");
        assert_eq!(
            result["Index"].as_u64(),
            Some(position as u64),
            "case {case:?}: every entry carries its own document's index, got {result}"
        );
        assert_tokens_are_spans_of_the_document(&case, text, result);
        assert_tags(&case, &tags_of(&case, result), expected);
    }
}
