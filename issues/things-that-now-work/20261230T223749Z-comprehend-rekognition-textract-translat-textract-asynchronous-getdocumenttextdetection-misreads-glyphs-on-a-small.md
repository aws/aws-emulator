Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities
Issue-Key: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities|run#25|AssertionError|assert score >= _TOKEN_RECALL, (
Issue-Finder-Service: com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127 com.amazonaws.rekognition#RekognitionService com.amazonaws.textract#Textract com.amazonaws.translate#AWSShineFrontendService_20170701
Issue-Commit: fc1409f48d204de87dbe30fe2a02482494ccdbc7

# textract: asynchronous GetDocumentTextDetection misreads glyphs on a small-pixel-font PDF page, returning LINE text the page never drew

> _Note: this issue was identified against the code base at commit `fc1409f48d204de87dbe30fe2a02482494ccdbc7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDocumentTextDetection

## Description
Cause 1 of 1: the asynchronous text-detection path (StartDocumentTextDetection -> GetDocumentTextDetection) returns LINE blocks whose `Text` is a per-glyph corruption of the text the submitted PDF page actually drew. Failing check: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities.

Related open issue: 20261226T090000Z-textract-detectdocumenttext-garbles-glyphs-on-a-pixel-face-drawn-with-a-wider-pen.md describes the same glyph-substitution family on the SYNCHRONOUS DetectDocumentText path and mentions this PDF page in passing, but its Issue-Key binds only the rendered-image-matrix check, so this check's replay key is carried by no open issue and the asynchronous job path is not covered by it. Filing it here so the async read has a work item of its own; a fixer should expect the two to share a root cause in the recogniser.

AWS: Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json) models `GetDocumentTextDetectionResponse.Blocks: BlockList of Block`; `Block.Text` is documented "The word or line of text that's recognized by Amazon Textract", a LINE being "a string of space-delimited, contiguous words that are detected on a document page". The model states no accuracy floor, so the floor here is recorded behavior only: real Textract reads a legibly rendered page of plain lower-case ASCII English back essentially exactly, and the check accepts any read that recovers >= 0.8 of each rendered line's distinct tokens. The response is HTTP 200 with JobStatus SUCCEEDED in both AWS and the emulator; no modeled error (BadDocumentException, UnsupportedDocumentException) is involved — the divergence is purely in the content of `Block.Text`.

Emulator: the job reaches SUCCEEDED, DocumentMetadata.Pages is 2, PAGE blocks are [1, 2], the LINE count per page is right and the LINE tops descend the page in returned order — but on the second page, set in a smaller face, the recognised characters are wrong. The rendered line "contact billing@example.net for help" came back tokenised as ['contact', 'biiiing', 'exampie', 'net', 'for', 'heip'] — recall 0.50 against the >= 0.8 floor. The substitution is the lowercase letter `l` read as `i` (billing -> biiiing, example -> exampie, help -> heip) while word and line segmentation stay correct; the larger first page reads correctly, so the defect scales with glyph size, i.e. it is in the recogniser's per-mark naming, not in the PDF page split or the block tree.

Why: a client doing OCR over multi-page PDFs gets HTTP 200, a well-formed two-page block tree and no low-Confidence or Warnings signal, yet the text is words the document never contained. Everything downstream silently consumes the wrong text — in this very check the recovered page feeds Comprehend DetectPiiEntities (the corrupted `biiiing@exampie.net` no longer reads as an EMAIL span) and Translate, so a correctness failure in the recogniser is laundered into confident, wrong entity and translation results.

Fix: the glyph recogniser behind the text-detection read in the Textract service crate (the component that names each ink mark for the asynchronous StartDocumentTextDetection/GetDocumentTextDetection job, shared with DetectDocumentText), specifically its handling of small pixel faces where a stroke is as wide as the ground it leaves; not the job-state machine, the PDF page split or the Block serializer, all of which are correct here.

Traces: comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities (assertion at check line 190: "page 2: LINE 0 ['contact', 'biiiing', 'exampie', 'net', 'for', 'heip'] recovers 0.50 of rendered line ['contact', 'billing', 'example', 'net', 'for', 'help'], expected >= 0.8").

## Evidence
Expected (AWS): GetDocumentTextDetection on the two-page PDF returns, for page 2, a LINE block whose Text reproduces the rendered line "contact billing@example.net for help" — normalised tokens ['contact', 'billing', 'example', 'net', 'for', 'help'], token recall 1.0 (floor 0.8).

Actual (emulator): HTTP 200, JobStatus SUCCEEDED, DocumentMetadata.Pages 2, PAGE blocks [1, 2], correct LINE count and descending tops, but page 2 LINE 0 Text normalises to ['contact', 'biiiing', 'exampie', 'net', 'for', 'heip'] — recall 0.50. AssertionError: "page 2: LINE 0 ['contact', 'biiiing', 'exampie', 'net', 'for', 'heip'] recovers 0.50 of rendered line ['contact', 'billing', 'example', 'net', 'for', 'help'], expected >= 0.8". The substitution class is `l` -> `i`; the larger-font page 1 passes. No error code, no StatusMessage, no Warnings entry accompanies the bad read. (Bucket names, keys and JobIds are per-run values and are not part of the requirement; the requirement is that Block.Text reproduces the drawn words.)

## Steps to Reproduce
1. Render a two-page PDF: page 1 with plain lower-case English lines in a large face, page 2 with the lines "contact billing@example.net for help" and "the bridge crosses the wide river" in a small pixel face (ImageFont.load_default(size=34) over a 1700x2200 page at 200 dpi).
2. Put the PDF into an S3 bucket and call StartDocumentTextDetection with DocumentLocation.S3Object pointing at it.
3. Poll GetDocumentTextDetection(JobId=...) to SUCCEEDED and collect every page of Blocks.
4. For each page, take the LINE blocks in returned order and assert each block's Text recovers >= 0.8 of its rendered line's distinct lower-cased alphanumeric tokens.
5. Observe page 2 LINE 0 comes back as 'contact biiiing exampie net for heip' (recall 0.50) while page 1 reads correctly.
6. Replay comprehend__rekognition__textract__translate.two-page-pdf-text-detection-job-keeps-pages-and-feeds-translation-and-entities to see the assertion at line 190 fail.
