Issue-Source: trace-sweep-divergence
Issue-Trace: ddb-gsi-lsi-scan-esk-malformed-cursor-variants
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ddb-gsi-lsi-scan-esk-malformed-cursor-variants dynamodb-exclusive-start-key-nested-empty-attributevalue-rejected dynamodb-frctraj-legacy-scan-filter-mixing-and-casing dynamodb-gsi-lsi-cursor-missing-index-key-rejected dynamodb-legacy-filter-operator-violations-answered dynamodb-lone-violations-answered-with-or-without-count dynamodb-read-batch-and-transaction-constraint-violations-listed-together dynamodb-scan-query-exclusive-start-key-naming-only-a-non-key-attribute-rejected dynamodb-scan-unknown-index-precedence-hash-key-table dynamodb-trajwf-scan-limit-equals-item-count-pages-once-more scan-filter-function-operand-count-and-type-rejected ddb-index-cursor-key-type-mismatch-scan-and-query dynamodb-pagination-contracts dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity dynamodb-query-exclusive-start-key-against-sort-key-predicates dynamodb-query-exclusive-start-key-attributevalue-member-shape-rejected dynamodb-query-exclusive-start-key-number-range-validation-rejected gsi-query-exclusive-start-key-outside-boundary-rejected gsi-query-exclusive-start-key-shape-rejected lsi-query-exclusive-start-key-outside-boundary-rejected lsi-query-exclusive-start-key-shape-and-partition-key-omission-rejected query-base-table-full-key-equality-rejects-exclusive-start-key query-base-table-range-predicate-exclusive-start-key-foreign-partition-rejected query-exclusive-start-key-missing-sort-key-and-extra-attribute-rejected query-exclusive-start-key-shape-on-hash-only-table-rejected query-gsi-composite-index-exclusive-start-key-foreign-hash-and-range-rejected query-key-condition-expression-grammar-rejected query-gsi-full-key-equality-exclusive-start-key-returns-empty
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|4xx->4xx|$.message
Issue-Key: dynamodb|Query|4xx->4xx|$.message
Issue-Key: dynamodb|Query|2xx->4xx|$.Count
Issue-Key: dynamodb|Query|2xx->4xx|$.Items
Issue-Key: dynamodb|Query|2xx->4xx|$.ScannedCount
Issue-Key: dynamodb|Query|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 216357c97186ac76d1beae7442f2f86a0001e621

# dynamodb: ExclusiveStartKey validation appends the key-schema sentence and refuses a valid GSI start key (3 causes)

> _Note: this issue was identified against the code base at commit `216357c97186ac76d1beae7442f2f86a0001e621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Query

## Description
THIS BUNDLE CONTAINS 3 CAUSES. All three must be closed before submitting; each has its own fixture and step, and the replay report marks none of them owned by an open issue or blocked by a stub. They all sit in the ExclusiveStartKey (pagination cursor) acceptance/validation path shared by the dynamodb Scan and Query handlers: two of them get the refusal MESSAGE wrong, the third refuses a cursor AWS accepts.

Cause 1 of 3: Scan rejects a non-conforming ExclusiveStartKey with AWS's sentence plus an extra appended clause (fixture ddb-gsi-lsi-scan-esk-malformed-cursor-variants, step task#6; 18 steps in the cluster).
  AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): Scan.ExclusiveStartKey targets Key, a map<AttributeName, AttributeValue>, and Scan is @paginated with inputToken=ExclusiveStartKey / outputToken=LastEvaluatedKey. The model states no message text, so the wording is recorded behavior only: a start key that does not conform — one naming only a non-key attribute, one missing the index key, one whose member type does not match the attribute definition, one carrying a nested empty AttributeValue, one outside the index boundary — is refused 400 ValidationException whose Error.Message is exactly 'The provided starting key is invalid'. That string is fixed text in its entirety: AWS interpolates no attribute name, no table name, no index name and no value into it, and it is the SAME sentence for every one of those malformed-cursor shapes.
  Emulator: the same 400 and the same error class, but Error.Message is 'The provided starting key is invalid: The provided key element does not match the schema' — AWS's sentence with ': ' and the single-item key-schema sentence concatenated onto it.
  Why: Error.Message is part of the contract and clients/tests match it by equality, so every malformed-cursor refusal reads as a message this service never emits. Worse, the appended clause asserts a specific cause — that the key elements do not match the table's key schema — for cursors whose actual defect is something else (a non-key attribute named, an index key omitted, a value out of the attribute's number range), so a caller is pointed at the wrong correction.
  Fix: the ExclusiveStartKey validation used by the Scan handler's request validation in the dynamodb service crate — return AWS's fixed sentence alone for a non-conforming cursor instead of appending the key-schema detail produced by the shared key-comparison helper.
  Traces: ddb-gsi-lsi-scan-esk-malformed-cursor-variants#task#6 (plus #task#7/#task#8/#task#11/#task#12, dynamodb-exclusive-start-key-nested-empty-attributevalue-rejected#task#6/#task#7, dynamodb-gsi-lsi-cursor-missing-index-key-rejected#task#13/#task#17, dynamodb-scan-query-exclusive-start-key-naming-only-a-non-key-attribute-rejected#task#6, dynamodb-scan-unknown-index-precedence-hash-key-table#task#5, scan-filter-function-operand-count-and-type-rejected#task#12/#task#13 and the rest of the 18-step cluster).

Cause 2 of 3: Query rejects a non-conforming ExclusiveStartKey with the same wrongly-extended sentence (fixture ddb-index-cursor-key-type-mismatch-scan-and-query, step task#5; 32 steps in the cluster).
  AWS: Smithy: Query.ExclusiveStartKey targets Key and Query is @paginated the same way. Recorded behavior only: every non-conforming Query cursor — a type mismatch against the index key, a missing sort key, an extra attribute, a foreign partition value, a shape error on a hash-only table, a boundary miss on a GSI or an LSI — is refused 400 ValidationException with Error.Message exactly 'The provided starting key is invalid'. Fixed text throughout, identical to the Scan arm.
  Emulator: the same 400 and class with 'The provided starting key is invalid: The provided key element does not match the schema'.
  Why: same as cause 1, and it is the arm paging clients hit most — a Query pagination loop that probes a cursor cannot tell the recorded refusal from a key-schema refusal of a single-item write, since the emulator merges the two sentences.
  Fix: the same ExclusiveStartKey validation, on the Query handler's path — the two handlers must emit the one recorded sentence.
  Traces: ddb-index-cursor-key-type-mismatch-scan-and-query#task#5 (plus #task#6, dynamodb-gsi-lsi-cursor-missing-index-key-rejected#task#11/#task#15, dynamodb-pagination-contracts#task#13, dynamodb-query-and-scan-paging-start-keys-and-consumed-capacity#task#13, dynamodb-query-exclusive-start-key-against-sort-key-predicates#task#9, dynamodb-query-exclusive-start-key-attributevalue-member-shape-rejected#task#7/#task#8, dynamodb-query-exclusive-start-key-number-range-validation-rejected#task#6, gsi-query-exclusive-start-key-outside-boundary-rejected#task#12, gsi-query-exclusive-start-key-shape-rejected#task#10/#task#11, lsi-query-exclusive-start-key-outside-boundary-rejected#task#10/#task#12, lsi-query-exclusive-start-key-shape-and-partition-key-omission-rejected#task#10..#task#13, query-base-table-full-key-equality-rejects-exclusive-start-key#task#5, query-exclusive-start-key-missing-sort-key-and-extra-attribute-rejected#task#10/#task#11, query-exclusive-start-key-shape-on-hash-only-table-rejected#task#6 and the rest of the 32-step cluster).

Cause 3 of 3: a CONFORMING ExclusiveStartKey on a GSI full-key-equality Query is refused 400 instead of answering an empty page (fixture query-gsi-full-key-equality-exclusive-start-key-returns-empty, step task#7).
  AWS: Smithy: Query.ExclusiveStartKey targets Key; Query.Count and Query.ScannedCount target Integer with @default 0 and Items targets ItemList. For a Query against a global secondary index whose KeyConditionExpression pins both index key attributes by equality, a start key that carries the index key attributes AND the base-table key attributes is a valid cursor: AWS answers 200 with Count 0, Items [] and ScannedCount 0, and omits LastEvaluatedKey, because the cursor already sits at or past the end of the matching range. No error is raised — exhausting a cursor is a normal terminal page, not a validation failure.
  Emulator: 400 (expected 200) with no Count, Items or ScannedCount in the body at all — it routes the conforming GSI cursor into the same ExclusiveStartKey rejection path as causes 1 and 2.
  Why: this is a wrong HTTP status, not just wrong text. A paging client that feeds a LastEvaluatedKey (or an equivalent caller-built cursor) back into the next Query gets a hard ValidationException instead of the empty final page that terminates the loop, so every GSI pagination loop over a fully-pinned key either aborts or retries forever, and Count/ScannedCount are absent for a caller that reads them unconditionally.
  Fix: the GSI branch of the Query handler's ExclusiveStartKey acceptance in the dynamodb service crate — a start key that supplies the index key plus the table key must be accepted, positioned against the index, and answered with an empty page when no item follows it, rather than being rejected as non-conforming.
  Traces: query-gsi-full-key-equality-exclusive-start-key-returns-empty#task#7.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 1065 fixtures replayed, 11516/11656 steps passed (score 98.8%), bootstrap_signal false, emulator_up true ('/__admin/health answered 200 and the :45713 data listener accepts') — dynamodb answers, so these are fidelity defects, not a bootstrap gap. 23 divergence clusters were reported; the three below carry empty owned_by and empty stub_path.

Cause 1 — divergence_key service=dynamodb|Scan|status=400->400|keys=$.message, fixture ddb-gsi-lsi-scan-esk-malformed-cursor-variants step task#6, affected_count 18:
  expected $.message = 'The provided starting key is invalid'
  got      $.message = 'The provided starting key is invalid: The provided key element does not match the schema'
  (status 400 == 400 and the error class already match; only $.message diverges. The whole expected string is fixed text — no request or state value appears in it.)

Cause 2 — divergence_key service=dynamodb|Query|status=400->400|keys=$.message, fixture ddb-index-cursor-key-type-mismatch-scan-and-query step task#5, affected_count 32:
  expected $.message = 'The provided starting key is invalid'
  got      $.message = 'The provided starting key is invalid: The provided key element does not match the schema'

Cause 3 — divergence_key service=dynamodb|Query|status=200->400|keys=$.Count,$.Items,$.ScannedCount,status, fixture query-gsi-full-key-equality-exclusive-start-key-returns-empty step task#7, affected_count 1:
  status: expected 200, got 400
  $.Count:        expected 0,  got (absent)
  $.Items:        expected [], got (absent)
  $.ScannedCount: expected 0,  got (absent)

Model used (smithy_query, model_path services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): Scan.ExclusiveStartKey -> Key (map) and Query.ExclusiveStartKey -> Key (map); both operations @paginated {inputToken: ExclusiveStartKey, outputToken: LastEvaluatedKey, items: Items, pageSize: Limit}; QueryOutput/ScanOutput Count and ScannedCount -> Integer @default 0, Items -> ItemList. Neither operation models any message text for a cursor refusal, so the sentence is recorded behavior only.

Related but NOT covering these steps: 20261229T201017Z-dynamodb-400-refusal-messages-name-the-wrong-violation.md also concerns dynamodb 400 message text (and its cause 3 discusses the 'The provided key element does not match the schema' sentence on single-item writes), but it carries none of the three replay keys above and does not cover the ExclusiveStartKey path or the wrong-status cause 3.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus simparity-wire-aws-v1. Re-replay EVERY fixture#step named in Issue-Trace/Issue-Step and Issue-Trace-Ids before closing — the three causes are separate and closing one does not prove the others.
1. Cause 1: CreateTable(<t>, pk HASH / sk RANGE, with a GSI and an LSI), put a few items, then Scan(TableName=<t>, IndexName=<gsi>, ExclusiveStartKey=<a key that names only a non-key attribute>) with client-side validation disabled. Assert 400 + ValidationException (already right) and Error.Message EXACTLY 'The provided starting key is invalid', with nothing appended. Repeat for the other malformed-cursor shapes in the cluster: a cursor missing the index key, a cursor whose member type mismatches the attribute definition, a cursor containing a nested empty AttributeValue, and a cursor whose number value is out of range — all must answer that one sentence. Replay ddb-gsi-lsi-scan-esk-malformed-cursor-variants task#6/#7/#8/#11/#12 and the other fixtures listed under cause 1's Traces.
2. Cause 2: the same against Query — Query(TableName=<t>, IndexName=<gsi>, KeyConditionExpression=<index key equality>, ExclusiveStartKey=<a cursor whose index key member has the wrong type>). Error.Message must be exactly 'The provided starting key is invalid'. Repeat for a missing sort key, an extra attribute, a foreign partition value, a hash-only table and LSI/GSI boundary misses. Replay ddb-index-cursor-key-type-mismatch-scan-and-query task#5/#6 plus the fixtures listed under cause 2's Traces.
3. Cause 3: CreateTable(<t>) with a GSI over (gpk HASH, gsk RANGE), put items, then Query(TableName=<t>, IndexName=<gsi>, KeyConditionExpression='gpk = :p AND gsk = :s', ExclusiveStartKey={gpk, gsk, pk, sk all present and conforming}). The response must be 200 with Count=0, Items=[], ScannedCount=0 and no LastEvaluatedKey — NOT a 400. Replay query-gsi-full-key-equality-exclusive-start-key-returns-empty#task#7.
4. Regression guards for all three: a genuinely non-conforming cursor must STILL be refused 400 ValidationException (with the bare sentence), a single-item write with a key that does not match the key schema must STILL answer 'The provided key element does not match the schema' on its own, and normal multi-page Scan/Query paging (feeding LastEvaluatedKey back) must still return the same pages it does today.
