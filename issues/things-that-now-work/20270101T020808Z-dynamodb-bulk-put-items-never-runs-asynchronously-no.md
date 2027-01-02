Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.cancel-bulk-put-items-keeps-rows-written-before-the-cancel dynamodb.start-bulk-put-items-while-a-load-runs-on-the-table-rejected dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.cancel-bulk-put-items-keeps-rows-written-before-the-cancel|_first_progress#17|AssertionError|assert status == "IN_PROGRESS", (
Issue-Key: dynamodb.start-bulk-put-items-while-a-load-runs-on-the-table-rejected|_writing#20|AssertionError|assert desc["BulkOperationStatus"] == "IN_PROGRESS", (
Issue-Key: dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected|_error#13|AssertionError|raise AssertionError(f'{what}: the call was ACCEPTED; real AWS rejects it')
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 894e813625729d6a69f0d9a0151529e0496ddc4e

# DynamoDB bulk put items never runs asynchronously (no IN_PROGRESS/progress, no one-load-per-table refusal) and SearchVectors accepts range comparators on an INLINE_FILTER attribute

> _Note: this issue was identified against the code base at commit `894e813625729d6a69f0d9a0151529e0496ddc4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBulkPutItems

## Description
This issue bundles 2 distinct root causes in the dynamodb emulator. Both must be closed before submitting.

Cause 1 of 2: a bulk put load is applied entirely inside the StartBulkPutItems call, so it has no observable IN_PROGRESS phase, no advancing ProcessedItemCount, no reachable cancel path, and no one-load-at-a-time guard on the table.
AWS: Smithy: StartBulkPutItems input MaxWriteRequestUnits (BulkOperationMaxWriteRequestUnits, @range min 1024) — BulkOperationDescription.MaxWriteRequestUnits doc: "The maximum write request unit rate configured for the bulk operation"; BulkOperationStatus enum values IN_PROGRESS ("DynamoDB is processing the input"), COMPLETED, CANCELLING ("DynamoDB accepted a cancellation request and is stopping the operation"), CANCELLED ("DynamoDB stopped the operation after a cancellation request"); BulkOperationDescription.ProcessedItemCount ("The number of input items that DynamoDB has processed"); BulkOperationDescription.EndTime ("DynamoDB omits this value while the operation remains in progress"); StartBulkPutItems errors include ResourceInUseException. So on AWS the load is a long-running task: after the start returns, DescribeBulkOperation reports BulkOperationStatus IN_PROGRESS with ProcessedItemCount climbing from 0 towards the staged total at no more than the configured write-unit rate, CancelBulkOperation answers CANCELLING and the operation settles CANCELLED with FailureCode RequestCancelled, and a second StartBulkPutItems naming the same table while a load is running is refused ResourceInUseException. That refusal's message is fixed text with no request- or state-derived parts: "Table has ongoing bulk operations, please wait and try again".
Emulator: the handler applies the whole staged source synchronously under the starting call — its own doc states it: services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/start_bulk_put_items.rs ("MaxWriteRequestUnits is the throughput the operation may consume while it runs ... neither changes what the call answers or what it writes — this emulator applies the whole source under the call that started it, so there is no rate to bound and no long-running task to report progress of"), with the status derived only from one STATUS_TRANSITION span. In replay the very first DescribeBulkOperation issued after the start already reports a terminal status with the full staged count: 'the load reached COMPLETED before any progress was reported; processed 3000 of 3000' for 30 staged objects of 100 records of ~60 KB at MaxWriteRequestUnits=1024 (a load AWS needs minutes for), and 'the first load reached COMPLETED before it reported progress' for the 20-object load in the second check. Because the load is never running, the second check never even reaches its assertion that a concurrent start is refused.
Why: a client that polls DescribeBulkOperation to drive progress (ProcessedItemCount / ProcessedInputBytes vs TotalInputBytes, EndTime absent while running) sees an operation that is finished before it can be observed, so progress reporting and any cancel logic are untestable and CancelBulkOperation on a live load is unreachable; and the table's one-bulk-operation-at-a-time invariant is missing, so a second StartBulkPutItems is accepted and two loads write the same table concurrently where AWS refuses the second with ResourceInUseException.
Fix: StartBulkPutItems' handler and the bulk-operation state machine (the record's status/progress derivation read by DescribeBulkOperation, ListBulkOperations and CancelBulkOperation) — schedule the load over a span derived from the staged bytes and MaxWriteRequestUnits, advance ProcessedItemCount/ProcessedInputBytes over that span instead of jumping to the total, and refuse a start naming a table that already has a non-terminal operation with ResourceInUseException. Related but NOT covering: open issue 20261209T164212Z-dynamodb-describe-responses-omit-modeled-members-and-misreport.md covers only missing/miscomputed members of BulkOperationDescription, not the absence of the asynchronous phase.
Traces: dynamodb.cancel-bulk-put-items-keeps-rows-written-before-the-cancel, dynamodb.start-bulk-put-items-while-a-load-runs-on-the-table-rejected.

Cause 2 of 2: SearchVectors accepts a range comparator in SearchConditionExpression against an INLINE_FILTER search-schema attribute, which AWS refuses.
AWS: recorded behavior only — Smithy models SearchVectors.SearchConditionExpression merely as a String and lists no ValidationException on the operation, so the restriction is not in the model; the recording shows AWS refusing an expression that compares an INLINE_FILTER attribute with > or < with HTTP 400 ValidationException and the message "Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression", which is entirely fixed text (no attribute name, value or index name is interpolated). Equality on the same attribute is accepted and filters the results.
Emulator: both 'price > :p' and 'price < :p' are ACCEPTED on a vector index whose SearchSchema declares price as INLINE_FILTER — the call returns 200 with SearchResults instead of the ValidationException ('the call was ACCEPTED; real AWS rejects it'). The equality positive control in the same check passes, so the divergence is specifically the comparator admitted.
Why: a client that codes against AWS gets filtered results from the emulator for a query production refuses outright, so a mis-specified filter passes every emulator-backed test and fails in production with ValidationException; error-handling paths for that refusal are never exercised.
Fix: SearchVectors' validation of SearchConditionExpression — admit only the equality comparator against an INLINE_FILTER attribute and raise ValidationException with the message above for any other comparator, before the search runs.
Traces: dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected.

## Evidence
All three checks are from the simparity-behavioral-aws-v1 replay against this checkout, under service heading '### dynamodb'. None is marked ALREADY FILED or OWNED by an open issue.

Cause 1:
- dynamodb.cancel-bulk-put-items-keeps-rows-written-before-the-cancel — AssertionError at check_dynamodb_cancel_bulk_put_items_keeps_rows_written_before_the_cancel.py:100 (_first_progress): "the load reached 'COMPLETED' before any progress was reported; processed 3000 of 3000". Expected: the first DescribeBulkOperation after StartBulkPutItems reports BulkOperationStatus 'IN_PROGRESS' (with ProcessedItemCount growing from 0), so that CancelBulkOperation can answer 'CANCELLING' and the operation can settle ('CANCELLED', FailureCode 'RequestCancelled'). Actual: status already terminal 'COMPLETED' with ProcessedItemCount == the full staged total (3000) on the first read; the cancel lifecycle is unreachable.
- dynamodb.start-bulk-put-items-while-a-load-runs-on-the-table-rejected — AssertionError at check_dynamodb_start_bulk_put_items_while_a_load_runs_on_the_table_rejected.py:97 (_writing): "the first load reached 'COMPLETED' before it reported progress". Expected: while the first load is IN_PROGRESS, a second StartBulkPutItems on the same table is refused with code 'ResourceInUseException' and message 'Table has ongoing bulk operations, please wait and try again', writing nothing. Actual: the first load is already COMPLETED on the first describe, so no load is ever concurrent and the refusal is never produced.
- Emulator source corroboration: services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/ops/start_bulk_put_items.rs, module doc lines 64-68: "this emulator applies the whole source under the call that started it, so there is no rate to bound and no long-running task to report progress of".

Cause 2:
- dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected — AssertionError at check_dynamodb_deep_dynamodb_1_ddbvec_inline_filter_range_comparator_rejected.py:91 (_error): "SearchConditionExpression 'price > :p' on an INLINE_FILTER attribute: the call was ACCEPTED; real AWS rejects it". Expected: HTTP 400 ValidationException with Message 'Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression' for both 'price > :p' and 'price < :p'. Actual: a 200 response carrying SearchResults. The preceding positive controls in the same check pass (unfiltered TopK=10 returns p0..p3; 'price = :p' with :p={'N':'20'} returns exactly ['p2']).

## Steps to Reproduce
Cause 1 (bulk put has no asynchronous phase and no per-table guard):
1. Boot the emulator from this checkout.
2. Create an S3 bucket and stage several gzipped DYNAMODB_JSON objects holding a few thousand records of ~60 KB each (e.g. 30 objects x 100 records).
3. CreateTable (PAY_PER_REQUEST, pk HASH) and wait for it to be ACTIVE.
4. Call StartBulkPutItems with that InputS3Configuration (InputFormat=DYNAMODB_JSON, InputCompressionType=GZIP), an OutputS3Configuration with OutputType=[ERROR], and MaxWriteRequestUnits=1024.
5. Immediately call DescribeBulkOperation on the returned BulkOperationArn: it answers BulkOperationStatus 'COMPLETED' with ProcessedItemCount equal to the whole staged total instead of 'IN_PROGRESS' with a partial count, so CancelBulkOperation can never be issued against a running load.
6. While step 4's load would still be running on AWS, call StartBulkPutItems again for the same TableName with a different key prefix: the emulator accepts it and returns a second ARN instead of refusing with ResourceInUseException / 'Table has ongoing bulk operations, please wait and try again'.
7. Re-replay dynamodb.cancel-bulk-put-items-keeps-rows-written-before-the-cancel and dynamodb.start-bulk-put-items-while-a-load-runs-on-the-table-rejected to confirm a fix.

Cause 2 (SearchVectors comparator validation):
1. CreateTable with KeySchema pk(HASH), AttributeDefinitions pk(S) and price(N), BillingMode PAY_PER_REQUEST, and one VectorIndexes entry: IndexName 'idx-price', VectorAttribute {AttributeName: 'emb'}, Dimensions 4, DistanceFunction EUCLIDEAN, Projection ALL, SearchSchema [{AttributeName: 'price', SearchSchemaElementType: 'INLINE_FILTER'}]. Wait until the table and the vector index report ACTIVE.
2. PutItem four items with pk p0..p3, price 0/10/20/30 and a 4-element 'emb' list.
3. Control: SearchVectors(TableName, IndexName='idx-price', TopK=10, SearchVector=[0,0,0,0], SearchConditionExpression='price = :p', ExpressionAttributeValues={':p':{'N':'20'}}) -> returns exactly p2 (passes today).
4. SearchVectors with SearchConditionExpression='price > :p' (and again '< :p'), ExpressionAttributeValues={':p':{'N':'15'}}: the emulator answers 200 with SearchResults; AWS answers 400 ValidationException 'Invalid SearchConditionExpression: Invalid comparator used in SearchConditionExpression'.
5. Re-replay dynamodb.deep-dynamodb-1-ddbvec-inline-filter-range-comparator-rejected to confirm a fix.
