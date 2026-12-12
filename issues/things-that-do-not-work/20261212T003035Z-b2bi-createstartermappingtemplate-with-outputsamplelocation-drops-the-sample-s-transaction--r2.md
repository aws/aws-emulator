Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: b2bi.create-starter-mapping-template-with-output-sample
Issue-Shape-Id: com.amazonaws.b2bi#B2BI
Issue-Key: b2bi.create-starter-mapping-template-with-output-sample|_assert_template_derived_from_sample#8|AssertionError|assert beg_segment["BEG_03"] == "PLACEHOLDER: PO123456", (
Issue-Finder-Service: com.amazonaws.b2bi#B2BI
Issue-Trace-Services: com.amazonaws.b2bi#B2BI
Issue-Commit: 8c869656677d0f0567c1aab58ec8a420c4283ff3

# CreateStarterMappingTemplate with outputSampleLocation drops the sample's transaction-body values instead of surfacing them as "PLACEHOLDER: <value>"

> _Note: this issue was identified against the code base at commit `8c869656677d0f0567c1aab58ec8a420c4283ff3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStarterMappingTemplate

## Description
One cause.

Cause 1 of 1: a starter mapping template generated from an `outputSampleLocation` sample carries the bare token `PLACEHOLDER` for every element INSIDE the transaction, discarding the values the sample document holds at those element positions. Failing check: b2bi.create-starter-mapping-template-with-output-sample.

AWS: recorded behavior only — the Smithy model constrains neither the template's content nor its shape (CreateStarterMappingTemplate: input `mappingType` (required, enum), `templateDetails` (required), `outputSampleLocation` (S3Location); output `mappingTemplate` (required String); errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ValidationException 400). Smithy documents `outputSampleLocation` only as "Specify the location of the sample EDI file that is used to generate the mapping template." The recording shows AWS reading that sample and deriving the template from it at BOTH levels, not only the envelope: an envelope element is echoed verbatim from the sample (e.g. `interchanges[0].ISA_06_SenderId`, `interchanges[0].ISA_13_InterchangeControlNumber` carry the sample's ISA06/ISA13 text), while a transaction-body element the sample filled is surfaced as a placeholder that still CARRIES the sampled value — the fixed text `PLACEHOLDER: ` followed by the value read from the sample at that element position. In the recording the X12_850 sample's `BEG*00*SA*PO123456**20230101~` yields `segments[].BEG_03 == "PLACEHOLDER: PO123456"` and its `PO1*1*10*EA*25.00**BP*WIDGET001*VN*WIDGET-A~` yields `PO1-8000_loop[0].PO1_09 == "PLACEHOLDER: WIDGET-A"`. The requirement is the template, not those values: the fixed part of the token is `PLACEHOLDER: `; `PO123456` and `WIDGET-A` are values taken from the request's sample object at BEG03 and PO109 respectively and are not part of the template. An element position the transaction set defines that the sample did not fill keeps the bare `PLACEHOLDER` (the recording asserts nothing beyond the sampled positions; Hypothesis: AWS has no value to carry there).

Emulator: the handler fills ONLY the envelope from the sample and leaves the transaction's body exactly as the transaction-set table was written, every element the bare constant `PLACEHOLDER`. The replay fails on the first body element it checks: `AssertionError: expected the PO number from the sample surfaced as a placeholder, got 'PLACEHOLDER'` for `BEG_03`. The behavior is deliberate in the handler's own documentation ("the sample fills the X12 ENVELOPE only … while the transaction's BODY stays the requested transaction set's own segment table, every element of it the bare PLACEHOLDER"), so it is a design divergence from the recording, not a crash. Because `CreateStarterMappingTemplate` returns the wrong template, the check never reaches its second half, which replays the same template through `TestMapping` and asserts the same sample-derived values survive in `mappedFileContent`; expect that half to need the corrected template too.

Why: `outputSampleLocation` exists so a caller can hand B2BI a specimen of the EDI it wants produced and get a template pre-populated from it. A client that greps the returned template for `PLACEHOLDER: ` to recover which sampled value belongs at each element position — or that shows the operator the sampled value beside each field it must map — finds nothing in the emulator: every body field is an indistinguishable bare `PLACEHOLDER`, so the sample's business data (purchase-order numbers, line-item ids) is silently lost and the derived-from-sample path becomes indistinguishable from the no-sample path. Tooling built against real AWS produces an empty or mis-populated mapping against the emulator.

Fix: in the CreateStarterMappingTemplate handler's sample-filling step — the recursion that currently stops at the transaction level and only rewrites envelope element text — extend derivation into the transaction's `segments` (including the grouped detail loop's occurrences) so an element position the parsed sample filled renders as the `PLACEHOLDER: ` prefix joined with the sampled value, while unsampled positions keep the bare token. The placeholder constant itself and the envelope path are unchanged; the template's keying and grouping must stay as they are.

Traces: b2bi.create-starter-mapping-template-with-output-sample (assertion on `segments[].BEG_03`, then `PO1-8000_loop[0].PO1_09`). Relevant code: services/service-com-amazonaws-b2bi-b2bi/src/ops/create_starter_mapping_template.rs — `PLACEHOLDER` constant at line 265, `placeholder()` at lines 852-854, `transaction_body()` at line 896, `fill_from_sample()` at lines 1420-1454 (the early `return` at line 1441 is where the body is deliberately left untouched).

## Evidence
Check: b2bi.create-starter-mapping-template-with-output-sample [mismatch]

Request replayed: s3.PutObject of an X12 850 sample containing `BEG*00*SA*PO123456**20230101~` and `PO1*1*10*EA*25.00**BP*WIDGET001*VN*WIDGET-A~`, then
b2bi.CreateStarterMappingTemplate(mappingType="JSONATA", templateDetails={x12:{transactionSet:"X12_850", version:"VERSION_4010"}}, outputSampleLocation={bucketName:<bucket>, key:"samples/sample-850-output.edi"}).

Expected (recorded AWS), in the parsed `mappingTemplate`:
  interchanges[0].ISA_06_SenderId.strip() == "SENDER"                     (passes today)
  interchanges[0].ISA_13_InterchangeControlNumber == "000000001"          (passes today)
  transaction.segments[*].BEG_03 == "PLACEHOLDER: PO123456"
  transaction.segments[*].PO1-8000_loop[0].PO1_09 == "PLACEHOLDER: WIDGET-A"

Actual (emulator):
  BEG_03 == "PLACEHOLDER"
  AssertionError: expected the PO number from the sample surfaced as a placeholder, got 'PLACEHOLDER'
  (raised at check_b2bi_create_starter_mapping_template_with_output_sample.py line 67, reached from run() line 44)

Fixed text vs values: `PLACEHOLDER: ` is the fixed text; `PO123456` and `WIDGET-A` are values read out of the request's sample object (BEG03 and PO109) — the bucket name, key and object contents vary per run and are not requirements.

No HTTP status or error code diverges: CreateStarterMappingTemplate answers 200 with a well-formed, non-empty template; only the template's body content diverges. The envelope assertions already pass, which localizes the defect to the body derivation.

## Steps to Reproduce
1. Boot the emulator and point botocore at it.
2. Create a bucket and put an X12 850 EDI sample as an object, e.g. body containing the segments
   `ISA*00*          *00*          *ZZ*SENDER         *ZZ*RECEIVER       *230101*1200*U*00401*000000001*0*P*>~`,
   `GS*PO*SENDER*RECEIVER*20230101*1200*1*X*004010~`, `ST*850*0001~`,
   `BEG*00*SA*PO123456**20230101~`, `N1*ST*ACME CORPORATION~`,
   `PO1*1*10*EA*25.00**BP*WIDGET001*VN*WIDGET-A~`, `SE*5*0001~`, `GE*1*1~`, `IEA*1*000000001~`.
3. Call b2bi.create_starter_mapping_template(mappingType="JSONATA",
   templateDetails={"x12": {"transactionSet": "X12_850", "version": "VERSION_4010"}},
   outputSampleLocation={"bucketName": <bucket>, "key": <key>}).
4. json.loads the returned `mappingTemplate` and read
   doc["interchanges"][0]["functional_groups"][0]["transactions"][0]["segments"], then the entry carrying `BEG_03`.
   Observed: "PLACEHOLDER". Expected: "PLACEHOLDER: PO123456".
   Likewise the `PO1-8000_loop`[0] entry's `PO1_09`: observed "PLACEHOLDER", expected "PLACEHOLDER: WIDGET-A".
5. Then call b2bi.test_mapping(fileFormat="JSON", inputFileContent="{}", mappingTemplate=<that template>) and
   double-json.loads `mappedFileContent`; the same sample-derived values must appear there.
6. Replay: run_behavioral_suite and re-run check b2bi.create-starter-mapping-template-with-output-sample.
