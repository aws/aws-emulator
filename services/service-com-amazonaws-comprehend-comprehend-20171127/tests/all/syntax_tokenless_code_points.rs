// SPDX-License-Identifier: CC0-1.0

//! Code points that carry no word content, in `DetectSyntax` and `BatchDetectSyntax`.
//!
//! RULE: a syntax token is a WORD of the submitted document, so a code point carrying
//! no word content at all — one of the Unicode general categories `Cc` (control), `Cf`
//! (format) and `Co` (private use) — opens no token: it is passed over exactly as
//! whitespace is, leaving a document written only of such code points with an EMPTY
//! `SyntaxTokens` list (answered, never refused) and leaving the words around one the
//! `TokenId` numbering and the offsets they have in the document itself.
//!
//! The rows differ along what the rule generalises over: the category the code point
//! belongs to, which code point of that category it is, how many of them a document
//! holds, where they stand (alone, heading the text, between two words, inside a word,
//! trailing a sentence), and whether any word stands beside them at all. Each row is
//! asserted through `BatchDetectSyntax` — alone in a batch and beside the other rows in
//! one batch — and through `DetectSyntax`, since batching changes how many documents a
//! request carries and never how one is segmented.

use serde_json::{json, Value};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::comprehend_client::Comprehend;

/// The language the documents of this suite are read in, one of the modelled
/// `SyntaxLanguageCode` values.
const LANGUAGE: &str = "en";

/// The documented ceiling on the number of documents in one batch, from
/// `BatchDetectSyntaxRequest$TextList` ("The list can contain a maximum of 25
/// documents"), which this suite's row tables are submitted in chunks of.
const MAX_BATCH_DOCUMENTS: usize = 25;

/// One code point of each category that carries no word content, named by the category
/// it belongs to.
///
/// The categories are the Unicode general categories the segmenter reads off the
/// character itself, so the catalog is a SAMPLE of each class rather than its
/// definition: the assertion below re-reads each row's own category, and the rows cover
/// code points the issue that motivated this suite never cited (BEL, ESC, the soft
/// hyphen, the zero-width joiner, the word joiner, a plane-16 private-use code point).
const TOKENLESS: &[(&str, char)] = &[
    ("Cc: NUL", '\u{0}'),
    ("Cc: BEL", '\u{7}'),
    ("Cc: ESC", '\u{1b}'),
    ("Cc: C1 application program command", '\u{9f}'),
    ("Cf: soft hyphen", '\u{ad}'),
    ("Cf: zero width space", '\u{200b}'),
    ("Cf: zero width joiner", '\u{200d}'),
    ("Cf: word joiner is not one — U+2060", '\u{2060}'),
    ("Cf: byte order mark", '\u{feff}'),
    ("Co: first private use code point", '\u{e000}'),
    ("Co: last private use code point of the BMP", '\u{f8ff}'),
    ("Co: plane 16 private use", '\u{10fffd}'),
];

/// Whether `character` belongs to one of the three categories this suite is about.
fn carries_no_token(character: char) -> bool {
    matches!(
        character.general_category(),
        GeneralCategory::Control | GeneralCategory::Format | GeneralCategory::PrivateUse
    )
}

/// Every token must carry its 1-based position as `TokenId`, a `Text` the offsets cut
/// out of the document, and no character that carries no word content; the texts of the
/// tokens must be `expected`.
fn assert_tokens(case: &str, text: &str, tokens: &[Value], expected: &[&str]) {
    let characters: Vec<char> = text.chars().collect();
    let texts: Vec<&str> = tokens
        .iter()
        .map(|token| token["Text"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        texts, expected,
        "case {case:?}: expected the tokens {expected:?}, got {texts:?}"
    );

    for (position, token) in tokens.iter().enumerate() {
        let expected_id = i64::try_from(position).expect("a test token count fits an i64") + 1;
        let token_id = token["TokenId"].as_i64().unwrap_or(-1);
        assert_eq!(
            token_id, expected_id,
            "case {case:?}: expected TokenId {expected_id} at position {position}, got \
             {token_id} in {token}"
        );

        let begin = token["BeginOffset"].as_i64().unwrap_or(-1);
        let end = token["EndOffset"].as_i64().unwrap_or(-1);
        assert!(
            begin >= 0 && end > begin && end <= i64::try_from(characters.len()).unwrap_or(0),
            "case {case:?}: expected 0 <= BeginOffset < EndOffset <= {}, got {token}",
            characters.len()
        );
        let begin = usize::try_from(begin).expect("a non-negative offset fits a usize");
        let end = usize::try_from(end).expect("a non-negative offset fits a usize");
        let sliced: String = characters[begin..end].iter().collect();
        assert_eq!(
            sliced.as_str(),
            token["Text"].as_str().unwrap_or_default(),
            "case {case:?}: the offsets must cut the token's own text out of the document, \
             got {sliced:?} at [{begin}, {end}) for {token}"
        );
        assert!(
            !sliced.chars().any(carries_no_token),
            "case {case:?}: a token is a word of the document, so it holds no code point \
             without word content, got {token}"
        );
    }
}

/// The `SyntaxTokens` `DetectSyntax` reports for `text` on its own.
async fn single(comprehend: &Comprehend, text: &str) -> Vec<Value> {
    comprehend
        .ok(
            "DetectSyntax",
            &json!({ "Text": text, "LanguageCode": LANGUAGE }),
        )
        .await["SyntaxTokens"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One `BatchDetectSyntax` call over `texts`, asserting the batch envelope — one result
/// per submitted document carrying its own `Index`, and an empty `ErrorList` — and
/// handing back each document's tokens.
async fn batch(comprehend: &Comprehend, case: &str, texts: &[String]) -> Vec<Vec<Value>> {
    let (status, output) = comprehend
        .call(
            "BatchDetectSyntax",
            &json!({ "TextList": texts, "LanguageCode": LANGUAGE }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a document of tokenless code points is answered, not refused, got \
         {status}: {output}"
    );
    assert_eq!(
        output["ErrorList"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: every document of the batch was analysed, so ErrorList must be \
         empty, got {output}"
    );
    let results = output["ResultList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ResultList array, got {output}"));
    assert_eq!(
        results.len(),
        texts.len(),
        "case {case:?}: expected one result per submitted document, got {output}"
    );
    results
        .iter()
        .enumerate()
        .map(|(position, result)| {
            assert_eq!(
                result["Index"].as_i64(),
                Some(i64::try_from(position).expect("a test batch size fits an i64")),
                "case {case:?}: expected the result at position {position} to carry Index \
                 {position}, got {result}"
            );
            result["SyntaxTokens"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .collect()
}

#[test]
fn every_catalog_code_point_is_one_of_the_three_tokenless_categories() {
    for (case, character) in TOKENLESS {
        assert!(
            carries_no_token(*character),
            "case {case:?}: {character:?} is of category {:?}, which is not one of Cc, Cf \
             or Co",
            character.general_category()
        );
    }
}

#[tokio::test]
async fn a_document_holding_no_token_answers_an_empty_token_list() {
    let comprehend = Comprehend::new();

    // One document per catalog row, each written only of that row's code point: alone,
    // repeated, and — for the last row — mixed with every other row's code point, so
    // the length and the category mix vary as well as the code point.
    let mut cases: Vec<(String, String)> = Vec::new();
    for (case, character) in TOKENLESS {
        cases.push(((*case).to_string(), character.to_string()));
        cases.push((format!("{case}, three of them"), character.to_string().repeat(3)));
    }
    cases.push((
        "every tokenless code point in one document".to_string(),
        TOKENLESS.iter().map(|(_, character)| *character).collect(),
    ));
    // Whitespace carries no token either, so a document mixing the two holds none.
    cases.push((
        "tokenless code points among whitespace".to_string(),
        " \u{feff}\t\u{200b}\n\u{0} ".to_string(),
    ));

    let texts: Vec<String> = cases.iter().map(|(_, text)| text.clone()).collect();
    // The rows submitted as batches, as a client submits a list of such documents,
    // chunked to the documented ceiling on one batch.
    let mut batched: Vec<Vec<Value>> = Vec::new();
    for (chunk, documents) in texts.chunks(MAX_BATCH_DOCUMENTS).enumerate() {
        batched.extend(batch(&comprehend, &format!("rows in batch {chunk}"), documents).await);
    }

    for (position, (case, text)) in cases.iter().enumerate() {
        assert_tokens(case, text, &batched[position], &[]);

        // And alone in a batch of its own, and through the single-document operation.
        let alone = batch(&comprehend, case, std::slice::from_ref(text)).await;
        assert_tokens(case, text, &alone[0], &[]);
        let detected = single(&comprehend, text).await;
        assert_eq!(
            detected, batched[position],
            "case {case:?}: DetectSyntax must report the tokens the batch entry reports, \
             got {detected:?} against {:?}",
            batched[position]
        );
    }
}

/// One row of [`BESIDE_WORDS`]: the case name, the document, and the `Text` of every
/// token it must come back as.
type Row = (&'static str, &'static str, &'static [&'static str]);

/// Documents mixing words with code points that carry no word content, paired with the
/// tokens they must come back as. The rows differ along where the tokenless code points
/// stand and along the category they belong to.
const BESIDE_WORDS: &[Row] = &[
    (
        "a byte order mark heading the text",
        "\u{feff}Seven quiet herons waded through the shallow river.",
        &[
            "Seven", "quiet", "herons", "waded", "through", "the", "shallow", "river", ".",
        ],
    ),
    (
        "a NUL trailing the text",
        "The dog barks loudly.\u{0}",
        &["The", "dog", "barks", "loudly", "."],
    ),
    (
        "a zero width space standing between two words",
        "cold\u{200b}coffee",
        &["cold", "coffee"],
    ),
    (
        "a soft hyphen inside a word",
        "co\u{ad}operate quickly",
        &["co", "operate", "quickly"],
    ),
    (
        "a private use code point between two sentences",
        "She runs.\u{e000}He walks.",
        &["She", "runs", ".", "He", "walks", "."],
    ),
    (
        "control codes around a figure",
        "\u{1b}Order\u{7}42\u{1b}",
        &["Order", "42"],
    ),
    (
        "a zero width joiner beside punctuation",
        "Wait\u{200d}... really?!",
        &["Wait", ".", ".", ".", "really", "?", "!"],
    ),
    (
        "no tokenless code point at all",
        "The column user_id holds it.",
        &["The", "column", "user_id", "holds", "it", "."],
    ),
];

#[tokio::test]
async fn words_beside_tokenless_code_points_keep_their_own_tokens_and_offsets() {
    let comprehend = Comprehend::new();

    let texts: Vec<String> = BESIDE_WORDS
        .iter()
        .map(|(_, text, _)| (*text).to_string())
        .collect();
    let batched = batch(&comprehend, "every row in one batch", &texts).await;

    for (position, (case, text, expected)) in BESIDE_WORDS.iter().enumerate() {
        assert_tokens(case, text, &batched[position], expected);
        let detected = single(&comprehend, text).await;
        assert_eq!(
            &detected, &batched[position],
            "case {case:?}: DetectSyntax must report the tokens the batch entry reports, \
             got {detected:?} against {:?}",
            batched[position]
        );
    }
}

#[tokio::test]
async fn a_tokenless_code_point_between_two_words_never_becomes_a_token_of_its_own() {
    let comprehend = Comprehend::new();

    // The whole catalog, each code point placed between the same two words: whichever
    // category it belongs to, the document holds exactly the two words.
    let texts: Vec<String> = TOKENLESS
        .iter()
        .map(|(_, character)| format!("blue{character}sky"))
        .collect();
    let batched = batch(&comprehend, "the whole catalog between two words", &texts).await;

    for (position, (case, _)) in TOKENLESS.iter().enumerate() {
        assert_tokens(case, &texts[position], &batched[position], &["blue", "sky"]);
    }
}
