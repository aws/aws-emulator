Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend.batch-detect-syntax-answers-batch-whose-every-entry-has-no-token
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend.batch-detect-syntax-answers-batch-whose-every-entry-has-no-token|run#11|AssertionError|assert by_index[index] == [], f"entry {index} {text!r} got tokens {by_index[index]!r}"
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 2d10a09a1143a242aa6052e8ca3142034d71cae9

# comprehend: BatchDetectSyntax/DetectSyntax emit PUNCT tokens for text that holds no token (NUL, private-use code points, zero-width spaces, BOM)

> _Note: this issue was identified against the code base at commit `2d10a09a1143a242aa6052e8ca3142034d71cae9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDetectSyntax

## Description
Cause 1 of 1: the syntax tokenizer treats every non-whitespace code point as a token, so text consisting only of characters that carry no word content is returned as a PUNCT token instead of as an empty SyntaxTokens list. Failing check: comprehend.batch-detect-syntax-answers-batch-whose-every-entry-has-no-token.

AWS: Smithy: BatchDetectSyntax input TextList -> CustomerInputStringList (@required, @length min 1), LanguageCode -> SyntaxLanguageCode; output ResultList -> ListOfDetectSyntaxResult (@required) and ErrorList -> BatchItemErrorList (@required); modeled errors BatchSizeLimitExceededException, InvalidRequestException, TextSizeLimitExceededException, UnsupportedLanguageException, InternalServerException. DetectSyntax has the same input/LanguageCode shape and output SyntaxTokens -> ListOfSyntaxTokens. The model does not enumerate which code points tokenize; recorded behavior only: real Comprehend answers an entry whose text holds no token (a lone NUL U+0000, a private-use code point U+E000, a run of zero-width spaces U+200B, a byte order mark U+FEFF) with HTTP 200, one ResultList element per Index, SyntaxTokens == [] for that entry, and ErrorList == [] — such an entry is answered, never refused — and DetectSyntax on the same text alone answers the same empty SyntaxTokens.

Emulator: BatchDetectSyntax(TextList=['\x00', '\ue000', '\u200b\u200b', '\ufeff'], LanguageCode='en') returns HTTP 200 with ErrorList == [] (correct) but Index 0 carries SyntaxTokens [{'TokenId': 1, 'Text': '\x00', 'BeginOffset': 0, 'EndOffset': 1, 'PartOfSpeech': {'Tag': 'PUNCT', 'Score': 1.0}}] instead of []. The emulator's tokenizer classifies any character that is not whitespace and not alphanumeric as PUNCT, so control characters, private-use code points, zero-width spaces and the BOM all become tokens. DetectSyntax on the same single text is served by the same tokenizer and so agrees with the batch but disagrees with AWS.

Why: a client that counts tokens, computes offsets, or filters parts of speech sees phantom PUNCT tokens for text that AWS reports as tokenless. Invisible formatting characters (BOM at the head of a UTF-8 file, zero-width joiners/spaces inside words) are common in real input, so token counts, TokenId numbering and BeginOffset/EndOffset spans drift from AWS for ordinary documents, not just for the degenerate all-tokenless case this check isolates. Code that asserts 'no tokens means no content' never reaches that branch against the emulator.

Fix: the syntax tokenizer used by the DetectSyntax / BatchDetectSyntax handlers (the token-segmentation step shared by both operations). Characters with no word content must not open a token: Unicode categories Cc (control, incl. U+0000), Cf (format, incl. U+200B zero-width space and U+FEFF BOM) and Co (private use, incl. U+E000) are skipped rather than emitted as PUNCT, and a text made only of such characters yields SyntaxTokens == [] while still being answered (200, ErrorList empty, one ResultList entry per Index with its original Index). TokenId numbering and BeginOffset/EndOffset of the remaining tokens must be computed after those characters are skipped, and DetectSyntax must stay byte-identical to the corresponding batch entry.

Traces: comprehend.batch-detect-syntax-answers-batch-whose-every-entry-has-no-token — its control sentence ('Seven quiet herons waded through the shallow river.') tokenizes correctly, so the divergence is isolated to tokenless code points.

## Evidence
Check: comprehend.batch-detect-syntax-answers-batch-whose-every-entry-has-no-token
Request: comprehend.batch_detect_syntax(TextList=['\x00', '\ue000', '\u200b\u200b', '\ufeff'], LanguageCode='en')

Expected (AWS): HTTP 200; ErrorList == []; ResultList has one entry per Index 0..3; every entry's SyntaxTokens == []; detect_syntax(Text=<same text>, LanguageCode='en') returns the same empty SyntaxTokens.

Actual (emulator): HTTP 200, ErrorList == [], but Index 0 returns
  SyntaxTokens = [{'TokenId': 1, 'Text': '\x00', 'BeginOffset': 0, 'EndOffset': 1, 'PartOfSpeech': {'Tag': 'PUNCT', 'Score': 1.0}}]
Assertion raised: AssertionError: entry 0 '\x00' got tokens [{'TokenId': 1, 'Text': '\x00', 'BeginOffset': 0, 'EndOffset': 1, 'PartOfSpeech': {'Tag': 'PUNCT', 'Score': 1.0}}]

Control in the same check passed: TextList=['Seven quiet herons waded through the shallow river.'] produced tokens whose Text matches Text[BeginOffset:EndOffset] and includes 'herons', so general tokenization works; only tokenless code points diverge.

## Steps to Reproduce
1. Boot the emulator and point a botocore comprehend client at it.
2. Control: comprehend.batch_detect_syntax(TextList=['Seven quiet herons waded through the shallow river.'], LanguageCode='en') -> tokens index the text correctly.
3. comprehend.batch_detect_syntax(TextList=['\x00', '\ue000', '\u200b\u200b', '\ufeff'], LanguageCode='en').
4. Inspect ResultList: for each Index, SyntaxTokens is expected to be []. Observe Index 0 carries a PUNCT token for '\x00'.
5. comprehend.detect_syntax(Text='\x00', LanguageCode='en') shows the same phantom token, confirming the shared tokenizer.
