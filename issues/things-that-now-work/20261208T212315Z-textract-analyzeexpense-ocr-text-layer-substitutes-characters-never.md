Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.analyze-expense-extracts-summary-fields
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.analyze-expense-extracts-summary-fields|run#10|AssertionError|assert "TOTAL" in all_block_text, f"expected TOTAL label in OCR text: {all_block_text!r}"
Issue-Commit: 5a559c2399ac1259064f987c897863679d06d395

# Textract AnalyzeExpense OCR text layer substitutes characters never drawn on the page: a receipt drawing 'RECEIPT / TOTAL $12.34 / DATE 01/02/2023' reads back as 'REGEIPT / TOT1AL $12.34 / DATE01O2/2023'

> _Note: this issue was identified against the code base at commit `5a559c2399ac1259064f987c897863679d06d395`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AnalyzeExpense

## Description
Cause 1 of 1: AnalyzeExpense's recognized text layer (ExpenseDocuments[].Blocks[].Text, and by extension the SummaryFields it is built from) returns glyphs that were never rendered on the submitted page: letters are swapped for visually similar letters/digits (C->G, A->1, 0->O) and inter-token whitespace is dropped. This is the AnalyzeExpense instance of the same text-layer defect already filed for other Textract data-plane operations (open issues 20261206T180837Z-textract-ocr-text-layer-substitutes-characters-never-drawn.md, 20261206T205026Z-textract-detectdocumenttext-inline-document-bytes-ocr-substitutes-characters.md, 20261030T113700Z-textract-detectdocumenttext-positive-control-after-a-rejected-corrupt-image.md and 20261207T090000Z-textract-analyzedocument-forms-value-reads-a-crossbarred-stem-as-a-bare-stem.md); none of those names AnalyzeExpense or its expense-analysis handler, so this operation is uncovered.

AWS: Smithy: AnalyzeExpense(Document) -> AnalyzeExpenseResponse{DocumentMetadata, ExpenseDocuments: ExpenseDocumentList}; each ExpenseDocument carries SummaryFields (ExpenseField, whose Type/LabelDetection/ValueDetection each carry a detected Text) and Blocks (Block.Text = "The word or line of text that's recognized by Textract"). AWS returns, for a successfully analyzed page (HTTP 200, no error), a text layer transcribing the glyphs actually present on the page: a receipt whose rendered lines are "RECEIPT", "TOTAL $12.34", "DATE 01/02/2023" yields LINE/WORD Block.Text values spelling those same strings, with the label token ("TOTAL") and the amount ("$12.34") each recoverable, and the inter-token space in "DATE 01/02/2023" preserved as a WORD boundary. Textract models a page it cannot read as a refusal (BadDocumentException / UnsupportedDocumentException, HTTP 400) rather than as a 200 carrying invented glyphs. The exact per-glyph accuracy on arbitrary scans is not modelled, but the requirement exercised here is that text drawn as clean large-scale rendered type comes back as the characters drawn, not as different characters.

Emulator: the call returns HTTP 200 with non-empty ExpenseDocuments and non-empty SummaryFields, but the joined Block.Text of the single expense document is 'REGEIPT REGEIPT TOT1AL $12.34 TOT1AL $12.34 DATE01O2/2023 DATE01O2/2023' for a page that drew only "RECEIPT", "TOTAL $12.34" and "DATE 01/02/2023". Three independent substitutions appear: RECEIPT -> REGEIPT (C read as G), TOTAL -> TOT1AL (A read as digit 1), and DATE 01/02/2023 -> DATE01O2/2023 (the space after DATE dropped and the leading 0 of 02 read as letter O). The amount '$12.34' does survive, so the page is being read rather than canned, which makes the wrong glyphs a transcription defect and not a fixture substitution.

Why: a client that keys off the label text of an expense field - the entire point of AnalyzeExpense, e.g. matching SummaryFields/Blocks for 'TOTAL', 'DATE', 'SUBTOTAL', 'TAX' - finds no such token at all, because the emulator spells it 'TOT1AL'. Totals extraction, date parsing (01O2/2023 is not a parseable date) and any assertion that the recognized text matches the document all fail against the emulator while succeeding against AWS, and the failure is silent: the response is a 200 with plausibly shaped SummaryFields, so the client mis-reads the receipt rather than erroring.

Fix: belongs in the recognition/text-layer component the AnalyzeExpense handler uses to produce Block.Text and the ExpenseField Label/Value detections - the same glyph-classification path implicated by the DetectDocumentText and AnalyzeDocument issues above, plus the word-segmentation step that dropped the space after 'DATE'. Whichever glyph classifier or confusable-character mapping emits G for C, 1 for A and O for 0 must transcribe the drawn glyph, and token boundaries present as whitespace in the rendered page must become WORD boundaries instead of being concatenated.

Traces: textract.analyze-expense-extracts-summary-fields (mismatch; assertion 'expected TOTAL label in OCR text' on the joined Block.Text shown above).

## Evidence
Check textract.analyze-expense-extracts-summary-fields renders a 420x~140 PNG scaled 6x containing the lines "RECEIPT", "TOTAL $12.34", "DATE 01/02/2023" and calls analyze_expense(Document={'Bytes': png_bytes}).

Expected (AWS): HTTP 200; ExpenseDocuments[0].SummaryFields non-empty; the joined upper-cased Block.Text of ExpenseDocuments[0] contains both '12.34' and 'TOTAL' - i.e. the transcription spells the glyphs drawn ('RECEIPT', 'TOTAL $12.34', 'DATE 01/02/2023'), with 'DATE' separated from '01/02/2023'.

Actual (emulator): HTTP 200, ExpenseDocuments and SummaryFields present, but joined Block.Text = 'REGEIPT REGEIPT TOT1AL $12.34 TOT1AL $12.34 DATE01O2/2023 DATE01O2/2023'. The '12.34' assertion passes; the 'TOTAL' assertion fails:
  AssertionError: expected TOTAL label in OCR text: 'REGEIPT REGEIPT TOT1AL $12.34 TOT1AL $12.34 DATE01O2/2023 DATE01O2/2023'

Divergences, by drawn string -> returned string (the drawn strings are the request's values; the returned strings are what the emulator invents):
  RECEIPT          -> REGEIPT      (C -> G)
  TOTAL $12.34     -> TOT1AL $12.34 (A -> 1)
  DATE 01/02/2023  -> DATE01O2/2023 (space dropped; 0 -> O)
The doubling of each string in the join is expected (LINE block plus its WORD blocks) and is not part of this divergence. No status code or error code diverges here: the response is a 200 whose text layer is wrong.

## Steps to Reproduce
1. Render a PNG containing clean, large rendered text on a white background with the three lines "RECEIPT", "TOTAL $12.34", "DATE 01/02/2023" (the check draws them with PIL ImageDraw at 10px indent, 40px line pitch, then upscales 6x with LANCZOS).
2. Call textract.analyze_expense(Document={"Bytes": <png bytes>}) against the emulator.
3. Join the text of every block that has one: " ".join(b["Text"].upper() for b in resp["ExpenseDocuments"][0]["Blocks"] if "Text" in b).
4. Observe the joined text contains 'REGEIPT', 'TOT1AL' and 'DATE01O2/2023'; searching it for the drawn label 'TOTAL' or for the date '01/02/2023' finds nothing. Against AWS both are present.

Replay: run behavioral check textract.analyze-expense-extracts-summary-fields.
